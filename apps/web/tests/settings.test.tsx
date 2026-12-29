/* The person's settings: those of this window alone, kept in this browser, and those the core keeps, on one screen. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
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
    render(<MemoryRouter><feature.Page /></MemoryRouter>)
    return followSettings
  }

  it('shows no setting before the core has said which there are', async () => {
    await show()
    expect(screen.queryAllByRole('switch')).toEqual([])
  })

  it('shows what the core declares in its own words, what this window keeps, and nothing else', async () => {
    core.reply('GET', /^\/settings$/, () => ({ sections: [{ id: 'models', title: 'Models', lead: null }, { id: 'extra', title: 'Something new', lead: null }], settings: [declared('extra.one', 'extra', 'A new one'), declared('models.idleUnload', 'models', 'Unload when idle')] }))
    const follow = await show()
    void follow(); await settle(20)
    const names = screen.getAllByRole('switch').map((s) => s.getAttribute('aria-label'))
    expect(names).toEqual(expect.arrayContaining(['Unload when idle', 'A new one', 'Desktop of windows', 'Stop when I speak']))
    // Those the core did not name are not shown, though a section has a place for them.
    expect(names).toHaveLength(5)
    expect(screen.queryByText('Not built yet')).toBeNull()
  })
})
