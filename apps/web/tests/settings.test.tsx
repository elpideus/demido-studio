/* The person's settings: those of this window alone, kept in this browser, and those the core keeps, on one screen. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { FakeCore, settle } from './fake-core'

let core: FakeCore
beforeEach(() => { core = new FakeCore(); localStorage.clear(); vi.resetModules() })

const OLD = 'demido-preview-settings', NEW = 'demido-settings'
const start = () => import('@/data/settings')

describe('the settings of this window', () => {
  it('are brought over from where they were kept, once', async () => {
    localStorage.setItem(OLD, JSON.stringify({ 'appearance.desktop': false, 'markets.candles': 'hollow' }))
    const first = await start()
    expect(first.setting('appearance.desktop', true)).toBe(false)
    expect(localStorage.getItem(OLD)).toBeNull()
    first.setSetting('markets.candles', undefined)
    vi.resetModules()
    const again = await start()
    expect(again.setting('appearance.desktop', true)).toBe(false)
    expect(again.setting('markets.candles', 'classic')).toBe('classic')
  })

  it('are not put back over newer ones', async () => {
    localStorage.setItem(NEW, JSON.stringify({ 'voice.bargeIn': false }))
    localStorage.setItem(OLD, JSON.stringify({ 'voice.bargeIn': true }))
    expect((await start()).setting('voice.bargeIn', true)).toBe(false)
    expect(localStorage.getItem(OLD)).toBeNull()
  })

  it('are the defaults when what is kept cannot be read', async () => {
    localStorage.setItem(OLD, '{"appearance.desktop": fal')
    expect((await start()).setting('appearance.desktop', true)).toBe(true)
  })
})

describe('the Settings screen', () => {
  const declared = (id: string, section: string, label: string) => ({ def: { id, section, label, desc: `What ${label} does.`, details: null, kind: { type: 'switch' }, default: true, built: true }, value: true, changed: false })
  const show = async () => {
    const { feature } = await import('@/features/settings')
    const { followSettings } = await start()
    render(<MemoryRouter initialEntries={['/settings']}><Routes><Route path="/settings/*" element={<feature.Page />} /><Route path="/signing-in" element={<p>The window for signing in</p>} /></Routes></MemoryRouter>)
    return followSettings
  }

  it('shows no setting before the core has said which there are', async () => {
    await show()
    expect(screen.queryAllByRole('switch')).toEqual([])
  })

  it('opens the window for signing in at once, without a page that only holds the way there', async () => {
    await show()
    fireEvent.click([...document.querySelectorAll<HTMLElement>('.scr__side .d-place')].find((p) => p.dataset.item === 'Signing in')!)
    expect(screen.getByText('The window for signing in')).toBeTruthy()
  })

  it('shows what the core declares in its own words, what this window keeps, and nothing else', async () => {
    core.reply('GET', /^\/settings$/, () => ({ sections: [{ id: 'models', title: 'Models', lead: null }, { id: 'extra', title: 'Something new', lead: null }], settings: [declared('extra.one', 'extra', 'A new one'), declared('models.idleUnload', 'models', 'Unload when idle')] }))
    const follow = await show()
    void follow(); await settle(20)
    // Every category in turn, as its place at the left opens it.
    const places = [...document.querySelectorAll<HTMLElement>('.scr__side .d-place')].map((p) => p.dataset.item!).filter((p) => p !== 'Signing in')
    expect(places).toEqual(expect.arrayContaining(['Models', 'Something new']))
    const names = new Set<string>()
    for (const place of places) {
      act(() => { fireEvent.click([...document.querySelectorAll<HTMLElement>('.scr__side .d-place')].find((p) => p.dataset.item === place)!) })
      await settle(5)
      for (const s of screen.queryAllByRole('switch')) names.add(s.getAttribute('aria-label')!)
    }
    // Those the core did not name are not shown, though a section has a place for them.
    expect([...names].sort()).toEqual(['A new one', 'Desktop of windows', 'Mark a message read when I open it', 'Show mail as text', 'Stop when I speak', 'Unload when idle'])
    expect(screen.queryByText('Not built yet')).toBeNull()
  })

  it('says who begins a new session, where that is left to Demido or the one chosen is gone', async () => {
    const first = (value: string) => ({ def: { ...declared('sessions.model', 'sessions', 'Begin new sessions with').def, kind: { type: 'text', secret: false, code: true }, default: '' }, value, changed: Boolean(value) })
    let value = ''
    core.reply('GET', /^\/settings$/, () => ({ sections: [{ id: 'sessions', title: 'Sessions', lead: null }], settings: [first(value)] }))
    core.reply('GET', /^\/models\/first$/, () => ({ model: 'Lumen-7B-Instruct-Q4_K_M', chosen: false }))
    const follow = await show()
    void follow(); await settle(20)
    act(() => { fireEvent.click([...document.querySelectorAll<HTMLElement>('.scr__side .d-place')].find((p) => p.dataset.item === 'Sessions')!) })
    await settle(350)
    expect(screen.getByText(/Now that is Lumen-7B/)).toBeTruthy()
    value = 'Gone-3B-Q4_K_M'
    void follow(); await settle(350)
    expect(screen.getByText(/Gone-3B.* is not here now, so Lumen-7B.* answers/)).toBeTruthy()
  })
})
