/* Updates: how one stands in words, its notes as a person reads them, and the one button. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import type { UpdatesNow } from '@/features/updates/store'
import { partOf, plainNotes, standing, stepOf, versionName } from '@/features/updates/words'
import { FakeCore, Refusal, settle } from './fake-core'

const now = (more: Partial<UpdatesNow> = {}): UpdatesNow => ({ version: '0.1.0', channel: 'stable', check: true, auto: false, how: 'itself', why_not: null, checking: false, checked_at: 1, offered: null, installing: null, problem: null, before: null, answering: false, ...more })
const offered = { version: '0.2.0+4f1c2aa', notes: '## What is new\n- Files in the new look', date: '2026-12-20T10:00:00Z', prerelease: false, page: 'https://example.test/release', installable: true }

describe('the words', () => {
  it('hold no mark of the source', () => {
    expect(versionName('0.2.0-beta.1+4f1c2aa')).toBe('0.2.0-beta.1')
    expect(standing(now({ offered })).title).toBe('Version 0.2.0 is there')
  })
  it('say in each case what is so', () => {
    expect(standing(now()).title).toBe('You have the newest version')
    expect(standing(now({ checked_at: null })).title).toBe('Not looked for a newer version yet')
    expect(standing(now({ problem: 'GitHub did not answer.' })).title).toBe('It is not known whether there is a newer version')
    expect(standing(now({ offered, answering: true })).text).toContain('A session is being answered')
    expect(standing(now({ offered, how: 'desktop', why_not: 'The desktop app updates it.' })).text).toBe('The desktop app updates it.')
    expect(standing(now({ offered: { ...offered, installable: false } })).text).toContain('nothing for this system')
  })
  it('say how far it is, where the step knows', () => {
    const i = { version: '0.2.0', step: 'downloading' as const, done: 10 * 1024 * 1024, total: 40 * 1024 * 1024 }
    expect([stepOf(i), partOf(i)]).toEqual(['Downloading: 10 MB of 40 MB', 25])
    expect([stepOf({ ...i, step: 'replacing' }), partOf({ ...i, step: 'replacing' })]).toEqual(['Putting it in place…', null])
  })
  it('leave out of the notes what only its makers read', () => {
    expect(plainNotes('<!-- made by a script -->\n- 4f1c2aa Files in the new look\n- The Vault too (`9e8d7c6b`)\n- 2026 ideas\n- decade old faults\n\n**Full Changelog**: https://example.test/compare')).toBe('- Files in the new look\n- The Vault too\n- 2026 ideas\n- decade old faults')
  })
})

describe('the screen', () => {
  let core: FakeCore
  beforeEach(() => { vi.resetModules(); core = new FakeCore() })
  const show = async (n: UpdatesNow, at = '') => {
    core.reply('GET', /^\/updates$/, () => n)
    const { feature } = await import('@/features/updates')
    render(<MemoryRouter initialEntries={[`/updates${at}`]}><feature.Page /></MemoryRouter>)
    await settle(20)
  }
  const press = async (el: HTMLElement) => { await act(async () => { fireEvent.click(el) }); await settle(20) }

  it('installs what is offered with one button, and shows how far it is', async () => {
    core.reply('POST', /^\/updates\/install$/, () => now({ offered, installing: { version: '0.2.0', step: 'downloading', done: 1, total: 4 } }))
    await show(now({ offered }))
    await press(screen.getByRole('button', { name: 'Install and start again' }))
    expect(core.all('POST', /install/)).toHaveLength(1)
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('25')
    expect(screen.queryByRole('button', { name: 'Install and start again' })).toBeNull()
  })
  it('waits for a session being answered', async () => {
    await show(now({ offered, answering: true }))
    expect((screen.getByRole('button', { name: 'Waits for the answer' }) as HTMLButtonElement).disabled).toBe(true)
  })
  it('offers the page of the release where this Demido does not install it itself, and promises nothing of how that goes', async () => {
    await show(now({ offered, how: 'development', why_not: 'This is a build from the source.' }))
    expect(screen.getByRole('link', { name: 'Its page' }).getAttribute('href')).toBe(offered.page)
    expect(screen.queryByText('If it goes wrong')).toBeNull()
  })
  it('says why when it could not be read, and tries again', async () => {
    core.reply('GET', /^\/updates$/, () => new Refusal(500, 'other', 'The disk is full.'))
    const { feature } = await import('@/features/updates')
    render(<MemoryRouter initialEntries={['/updates']}><feature.Page /></MemoryRouter>)
    await settle(20)
    expect(screen.getByText(/The disk is full\./)).toBeTruthy()
    core.reply('GET', /^\/updates$/, () => now())
    await press(screen.getByRole('button', { name: 'Try again' }))
    expect(screen.getByText('You have the newest version')).toBeTruthy()
  })
  it('keeps how it updates, the other parts and what it is as places', async () => {
    core.reply('GET', /^\/runtime$/, () => ({ installed: [{ name: 'llama.cpp b1 (Vulkan)', version: null }] }))
    core.reply('GET', /^\/browser$/, () => ({ kept: null }))
    await show(now(), '/parts')
    await press(document.querySelector<HTMLElement>('[data-item="How it updates"]')!)
    expect(screen.getAllByRole('switch')).toHaveLength(2)
    await press(document.querySelector<HTMLElement>('[data-item="About"]')!)
    expect(screen.getByText('GPL-3.0-or-later')).toBeTruthy()
  })
})
