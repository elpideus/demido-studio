/* Demido is away: what is said of it in each case, that it goes by itself, and that a browser signed out sees nothing. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { wordsOf, type AwayWords } from '@/app/away'
import type { Away, Reason } from '@/app/absence'
import { BREAKS, FakeCore, FakeSocket, Refusal } from './fake-core'

const lost = (reason: Reason | null, version: string | null = null): Away => ({ is: 'lost', reason, version })
const all = (w: AwayWords) => `${w.title} ${w.text}`

describe('the words', () => {
  it('say that what was typed and answered is safe, only where there was something', () => {
    for (const reason of ['stopped', 'ended', 'restarting', 'updating', 'back', null] as const) expect(all(wordsOf(lost(reason), false, false))).toContain('What you typed stays here')
    expect(all(wordsOf({ is: 'waiting' }, false, false))).not.toContain('What you typed')
  })
  it('say how to start it at once where it was stopped, and else after a while', () => {
    for (const reason of ['stopped', 'ended'] as const) expect(wordsOf(lost(reason), false, false).start).toBe(true)
    for (const away of [lost('restarting'), lost('updating'), lost('back'), lost(null), { is: 'waiting' } as const]) {
      expect(wordsOf(away, false, false).start).toBeFalsy()
      expect(wordsOf(away, true, false).start).toBe(true)
    }
  })
  it('put a device without a network before anything else, and never tell it to start Demido', () => {
    const w = wordsOf(lost(null), true, true)
    expect(w.title).toBe('This device is offline')
    expect(w.start).toBeUndefined()
  })
})

describe('the card', () => {
  let core: FakeCore
  beforeEach(() => { vi.resetModules(); core = new FakeCore(); FakeSocket.made = [] })
  const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms))
  const cards = () => [...document.querySelectorAll('.away')].map((c) => c.querySelector('.away__title')!.textContent)
  /** A window that is connected, with Demido `version` behind it. */
  async function connected() {
    const { useCore } = await import('@/data/core')
    const { Toasts } = await import('@/app/App')
    const Window = () => { useCore(); return <Toasts /> }
    render(<Window />)
    await pass(50)
    act(() => core.news.opens())
    await pass(50)
  }
  const gone = async () => {
    core.reply('GET', /^\/health$/, () => BREAKS)
    act(() => core.news.breaks())
    await pass(8000)
  }
  const inTime = async (f: () => Promise<void>) => { vi.useFakeTimers(); try { await f() } finally { vi.useRealTimers() } }

  it('says that it was stopped and how it is started, and goes when it answers again', () => inTime(async () => {
    await connected()
    expect(cards()).toEqual([])
    act(() => core.news.tells('server.stopping', null, { kind: 'asked', version: null }, 1))
    await gone()
    expect(cards()).toEqual(['Demido was stopped'])
    expect(document.querySelector('.away')!.textContent).toContain('demido serve')
    core.reply('GET', /^\/health$/, () => ({ status: 'ok', version: '0.0.0' }))
    await pass(12_000)
    act(() => core.news.opens())
    await pass(1000)
    expect(cards()).toEqual([])
    expect(screen.getAllByRole('status').some((s) => s.textContent?.includes('Demido answers again.'))).toBe(true)
  }))

  it('says that it is starting again, and after a minute what to do', () => inTime(async () => {
    await connected()
    act(() => core.news.tells('server.stopping', null, { kind: 'restart', version: null }, 1))
    await gone()
    expect(cards()).toEqual(['Demido is starting again…'])
    await pass(60_000)
    expect(cards()).toEqual(['Demido has not come back'])
  }))

  it('says that the computer ended it, and that it goes back to the version before', () => inTime(async () => {
    await connected()
    act(() => core.news.tells('server.stopping', null, { kind: 'system', version: null }, 1))
    await gone()
    expect(cards()).toEqual(['Demido has ended'])
    act(() => core.news.tells('server.stopping', null, { kind: 'back', version: '0.0.9' }, 2))
    await pass(1000)
    expect(cards()).toEqual(['Demido is going back to version 0.0.9…'])
  }))

  it('has a button that starts it in the desktop app, in place of what to type', () => inTime(async () => {
    vi.stubGlobal('__DEMIDO_DESKTOP__', { notices: true })
    try {
      await connected()
      act(() => core.news.tells('server.stopping', null, { kind: 'asked', version: null }, 1))
      await gone()
      expect(screen.getByRole('button', { name: 'Start Demido' })).toBeTruthy()
      expect(document.querySelector('.away')!.textContent).not.toContain('demido serve')
    } finally { vi.unstubAllGlobals() }
  }))

  it('offers to load the window again when Demido is another version than before, and leaves it to the person', () => inTime(async () => {
    await connected()
    act(() => core.news.tells('server.stopping', null, { kind: 'update', version: '0.2.0+4f1c2aa' }, 1))
    await gone()
    expect(cards()).toEqual(['Demido is changing to version 0.2.0…'])
    core.reply('GET', /^\/health$/, () => ({ status: 'ok', version: '0.2.0' }))
    await pass(12_000)
    act(() => core.news.opens())
    await pass(1000)
    expect(cards()).toEqual(['Demido is now version 0.2.0'])
    fireEvent.click(screen.getByRole('button', { name: 'Later' }))
    await pass(1000)
    expect(cards()).toEqual([])
  }))

  it('covers the window of a browser that was signed out, and does not say that Demido is away', () => inTime(async () => {
    await connected()
    core.reply('GET', /^\/settings\/server\.address$/, () => new Refusal(401, 'unauthorized', 'Not signed in.'))
    act(() => core.news.breaks())
    await pass(8000)
    expect(screen.getByRole('main', { name: 'This browser was signed out' })).toBeTruthy()
    expect(cards()).toEqual([])
    expect([...document.body.children].filter((e) => !e.classList.contains('gate')).every((e) => e.hasAttribute('inert'))).toBe(true)
  }))

  it('covers the windows taken out of Demido too, those taken out later with them, until it is let in again', async () => {
    const { Gate } = await import('@/app/gate')
    const { pageOpened } = await import('@/ui/pages')
    const page = () => { const f = document.createElement('iframe'); document.body.append(f); const d = f.contentDocument!; d.body.innerHTML = '<p>A private line</p>'; return d }
    const before = page(), later = page()
    const closed = pageOpened(before)
    const { unmount } = render(<Gate title="Signed out"><button>Sign in</button></Gate>)
    const closedLater = pageOpened(later)
    for (const d of [before, later]) {
      expect([d.body.hasAttribute('inert'), d.body.style.visibility, d.querySelectorAll('.gate--out').length]).toEqual([true, 'hidden', 1])
      const pressed = vi.fn()
      d.defaultView!.addEventListener('keydown', pressed)
      d.body.dispatchEvent(new (d.defaultView as unknown as typeof globalThis).KeyboardEvent('keydown', { key: 'a', bubbles: true }))
      expect(pressed).not.toHaveBeenCalled()
    }
    unmount()
    for (const d of [before, later]) expect([d.body.hasAttribute('inert'), d.body.style.visibility, d.querySelectorAll('.gate--out').length]).toEqual([false, '', 0])
    closed(); closedLater()
  })
})
