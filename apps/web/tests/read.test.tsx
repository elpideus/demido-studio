/* The one way of reading from the core (src/data/read.ts), and its news (src/data/core.ts). */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen } from '@testing-library/react'
import { onCoreEvent, useConnection } from '@/data/core'
import { change, refresh, useRead } from '@/data/read'
import { BREAKS, FakeCore, FakeSocket, Refusal, settle } from './fake-core'

let core: FakeCore
beforeEach(() => { core = new FakeCore() })

function Shown({ name }: { name: string }) {
  const { data, error } = useRead<string>(`/things/${name}`)
  return <p>{data ?? 'nothing yet'}{error && ` (${error})`}</p>
}

describe('reading', () => {
  it('shows an answer only under the key it was asked for', async () => {
    const { rerender } = render(<Shown name="a1" />)
    await settle()
    const first = core.last('GET', /a1/)
    rerender(<Shown name="b1" />)
    await settle()
    await core.last('GET', /b1/).answer(['b'])
    await first.answer(['a'])
    expect(screen.getByText('b')).toBeTruthy()
  })

  it('has one request under way, and reads once more for all that asked meanwhile', async () => {
    render(<><Shown name="a2" /><Shown name="a2" /></>)
    await settle()
    refresh('/things/'); await settle(60)
    refresh('/things/a2'); await settle(60)
    expect(core.all('GET', /a2/)).toHaveLength(1)
    await core.last('GET', /a2/).answer(['old'])
    expect(core.all('GET', /a2/)).toHaveLength(2)
    await core.last('GET', /a2/).answer(['new'])
    expect(screen.getAllByText('new')).toHaveLength(2)
    expect(core.all('GET', /a2/)).toHaveLength(2)
  })

  it('joins news that comes together into one reading', async () => {
    core.reply('GET', /a3/, () => ['x'])
    render(<Shown name="a3" />)
    await settle()
    for (let i = 0; i < 10; i++) refresh('/things/a3')
    await settle(80)
    expect(core.all('GET', /a3/)).toHaveLength(2)
  })

  it('keeps what it had when an error comes, and says so', async () => {
    render(<Shown name="a4" />)
    await settle()
    await core.last('GET', /a4/).answer(['kept'])
    refresh('/things/a4'); await settle(60)
    await core.last('GET', /a4/).breaks()
    expect(screen.getByText('kept (Demido is not answering.)')).toBeTruthy()
  })

  it('does not put an answer asked for before a change made here over the change', async () => {
    render(<Shown name="a5" />)
    await settle()
    await core.last('GET', /a5/).answer(['one'])
    refresh('/things/a5'); await settle(60)
    const before = core.last('GET', /a5/)
    act(() => change('/things/a5', () => ['two']))
    await before.answer(['one'])
    expect(screen.getByText('two')).toBeTruthy()
    await core.last('GET', /a5/).answer(['two, from the core'])
    expect(screen.getByText('two, from the core')).toBeTruthy()
  })
})

describe('the news', () => {
  it('reads everything shown again when it comes back, and says when it stays away', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] })
    const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })
    try {
      const heard = vi.fn()
      core.reply('GET', /a6/, () => ['there'])
      render(<Shown name="a6" />)
      const stop = onCoreEvent('thing.changed', heard)
      await pass(100)
      core.news.opens()
      core.news.tells('thing.changed', 'a6')
      expect(heard).toHaveBeenCalledTimes(1)
      expect(core.all('GET', /a6/)).toHaveLength(1)

      // A blink: read again, and not a word about it.
      core.news.breaks()
      await pass(1000)
      expect(useConnection.getState().lost).toBe(false)
      core.news.opens()
      await pass(100)
      expect(core.all('GET', /a6/)).toHaveLength(2)

      // Away for longer: a new one is tried, and not a word is lost of what is shown.
      const refused = core.news
      refused.breaks()
      await pass(3500)
      expect(useConnection.getState().lost).toBe(true)
      expect(core.news).not.toBe(refused)
      core.news.opens()
      core.news.tells('thing.changed', 'a6')
      await pass(100)
      expect(useConnection.getState().lost).toBe(false)
      expect(heard).toHaveBeenCalledTimes(2)
      expect(core.all('GET', /a6/)).toHaveLength(3)

      // The core says that this window fell behind.
      core.news.tells('events.missed', null)
      await pass(100)
      expect(core.all('GET', /a6/)).toHaveLength(4)
      stop()
      expect(FakeSocket.made.filter((s) => s.readyState === 1)).toHaveLength(1)
    } finally { vi.useRealTimers() }
  })

  /** What a minute of news is like, without waiting for it. */
  const inTime = async (does: (pass: (ms: number) => Promise<void>) => Promise<void>) => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
    const stop = onCoreEvent('thing.changed', () => {})
    const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })
    try {
      await pass(100)
      act(() => { window.dispatchEvent(new Event('online')); core.news.opens() })
      await does(pass)
    } finally {
      stop()
      act(() => { window.dispatchEvent(new Event('online')); core.news.opens() })
      vi.useRealTimers()
    }
  }
  const askedFrom = () => new URL(core.news.url).searchParams.get('after')

  it('goes on from the last number it was given', () => inTime(async (pass) => {
    core.news.tells('thing.changed', 'a', {}, 41)
    // What is told and not kept has no number.
    core.news.tells('thing.changed', 'a', {}, 0)
    core.news.breaks()
    await pass(1000)
    expect(core.news.url).toMatch(/^ws:\/\/localhost\/api\/v1\/events\/socket\?/)
    expect(askedFrom()).toBe('41')
    // The core says where it is also when nothing was stored since.
    core.news.opens()
    core.news.tells('events.here', null, { upto: 57 })
    core.news.breaks()
    await pass(1000)
    expect(askedFrom()).toBe('57')
  }))

  it('waits longer after each try, and tries at once when the network is back or the person looks', () => inTime(async (pass) => {
    const tries = () => FakeSocket.made.length
    core.reply('GET', /^\/settings\/server\.address$/, () => BREAKS)
    core.news.breaks()
    for (const pause of [1000, 2000, 4000]) {
      const before = tries()
      await pass(pause - 1)
      expect(tries()).toBe(before)
      await pass(1)
      expect(tries()).toBe(before + 1)
      core.news.breaks()
    }
    let before = tries()
    act(() => { window.dispatchEvent(new Event('online')) })
    expect(tries()).toBe(before + 1)
    core.news.breaks()
    act(() => { document.dispatchEvent(new Event('visibilitychange')) })
    expect(tries()).toBe(before + 2)
    // One that speaks is left alone when the person looks. After the network was away, it is not trusted.
    core.news.opens()
    before = tries()
    act(() => { document.dispatchEvent(new Event('visibilitychange')) })
    expect(tries()).toBe(before)
    act(() => { window.dispatchEvent(new Event('online')) })
    expect(tries()).toBe(before + 1)
  }))

  it('takes a connection that says nothing for dead, and one that says it is there for alive', () => inTime(async (pass) => {
    const first = core.news
    for (let i = 0; i < 8; i++) { await pass(15_000); first.tells('events.here', null, { upto: 1 }) }
    expect(core.news).toBe(first)
    await pass(46_000)
    expect(core.news).not.toBe(first)
    expect(first.readyState).toBe(3)
    // Also one that is never made.
    const second = core.news
    await pass(48_000)
    expect(core.news).not.toBe(second)
  }))

  it('tells a browser that was signed out from a core that is not there', () => inTime(async (pass) => {
    core.reply('GET', /^\/settings\/server\.address$/, () => BREAKS)
    core.news.breaks()
    await pass(3500)
    expect(useConnection.getState()).toMatchObject({ lost: true, signedOut: false })
    core.reply('GET', /^\/settings\/server\.address$/, () => new Refusal(401, 'no_key', 'This needs the key.'))
    core.news.breaks()
    await pass(100)
    expect(useConnection.getState()).toMatchObject({ lost: true, signedOut: true })
    act(() => { window.dispatchEvent(new Event('online')); core.news.opens() })
    expect(useConnection.getState()).toMatchObject({ lost: false, signedOut: false })
  }))

  it('comes as a stream where no WebSocket gets through, and as a WebSocket again once one does', () => inTime(async (pass) => {
    const heard = vi.fn()
    const stop = onCoreEvent('thing.changed', heard)
    let say: ReadableStreamDefaultController<Uint8Array>
    core.reply('GET', /^\/events\/stream$/, () => new ReadableStream<Uint8Array>({ start: (c) => { say = c } }))
    const streams = () => core.all('GET', /^\/events\/stream$/).length
    core.news.breaks()
    await pass(1000)
    core.news.breaks()
    await pass(2000)
    expect(streams()).toBe(0)
    core.news.breaks()
    const sockets = FakeSocket.made.length
    await pass(4000)
    expect([streams(), FakeSocket.made.length]).toEqual([1, sockets])
    // An event in two pieces, as a network cuts it.
    const line = `event: thing.changed\ndata: ${JSON.stringify({ seq: 9, id: '', at: 0, kind: 'thing.changed', subject: 'é', data: {} })}\nid: 9\n\n`
    const bytes = new TextEncoder().encode(line)
    const middle = bytes.indexOf(0xc3) + 1
    say!.enqueue(bytes.slice(0, middle)); await pass(10)
    say!.enqueue(bytes.slice(middle)); await pass(10)
    expect(heard).toHaveBeenCalledTimes(1)
    expect(heard.mock.calls[0][0]).toMatchObject({ seq: 9, subject: 'é' })
    expect(useConnection.getState().lost).toBe(false)
    // It breaks: the WebSocket is tried first.
    say!.close()
    await pass(1000)
    expect([streams(), FakeSocket.made.length]).toEqual([1, sockets + 1])
    expect(askedFrom()).toBe('9')
    core.news.opens()
    core.news.tells('thing.changed', 'a')
    expect(heard).toHaveBeenCalledTimes(2)
    stop()
  }))
})
