/* The one way of reading from the core (src/data/read.ts), and its news (src/data/core.ts). */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, render, screen } from '@testing-library/react'
import { onCoreEvent, useConnection } from '@/data/core'
import { change, refresh, useRead } from '@/data/read'
import { FakeCore, FakeStream, settle } from './fake-core'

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
      core.stream.opens()
      core.stream.tells('thing.changed', 'a6')
      expect(heard).toHaveBeenCalledTimes(1)
      expect(core.all('GET', /a6/)).toHaveLength(1)

      // A blink: read again, and not a word about it.
      core.stream.breaks()
      await pass(1000)
      expect(useConnection.getState().lost).toBe(false)
      core.stream.opens()
      await pass(100)
      expect(core.all('GET', /a6/)).toHaveLength(2)

      // Refused: the browser gives up, and the window does not.
      const refused = core.stream
      refused.breaks(true)
      await pass(3500)
      expect(useConnection.getState().lost).toBe(true)
      expect(core.stream).not.toBe(refused)
      core.stream.opens()
      core.stream.tells('thing.changed', 'a6')
      await pass(100)
      expect(useConnection.getState().lost).toBe(false)
      expect(heard).toHaveBeenCalledTimes(2)
      expect(core.all('GET', /a6/)).toHaveLength(3)

      // The core says that this window fell behind.
      core.stream.tells('events.missed', null)
      await pass(100)
      expect(core.all('GET', /a6/)).toHaveLength(4)
      stop()
      expect(FakeStream.open.filter((s) => s.readyState === 1)).toHaveLength(1)
    } finally { vi.useRealTimers() }
  })
})
