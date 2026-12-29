/* Demido is away: what is said of it in each case, that it goes by itself, and that a browser signed out sees nothing. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { wordsOf, type AwayWords } from '@/app/away'
import type { Away } from '@/app/absence'
import { BREAKS, FakeCore, FakeSocket, Refusal } from './fake-core'

const lost = (reason: 'stopped' | 'restarting' | 'updating' | null, version: string | null = null): Away => ({ is: 'lost', reason, version })
const all = (w: AwayWords) => `${w.title} ${w.text}`

describe('the words', () => {
  it('say that what was typed and answered is safe, only where there was something', () => {
    for (const reason of ['stopped', 'restarting', 'updating', null] as const) expect(all(wordsOf(lost(reason), false, false))).toContain('What you typed stays here')
    expect(all(wordsOf({ is: 'waiting' }, false, false))).not.toContain('What you typed')
  })
  it('say how to start it at once where it was stopped, and else after a while', () => {
    expect(wordsOf(lost('stopped'), false, false).start).toBe(true)
    for (const away of [lost('restarting'), lost('updating'), lost(null), { is: 'waiting' } as const]) {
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
    act(() => core.news.tells('server.stop_asked', null, {}, 1))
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
    act(() => core.news.tells('server.restart_asked', null, {}, 1))
    await gone()
    expect(cards()).toEqual(['Demido is starting again…'])
    await pass(60_000)
    expect(cards()).toEqual(['Demido has not come back'])
  }))

  it('offers to load the window again when Demido is another version than before, and leaves it to the person', () => inTime(async () => {
    await connected()
    act(() => core.news.tells('updates.installed', null, { from: '0.0.0', to: '0.2.0' }, 1))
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
})
