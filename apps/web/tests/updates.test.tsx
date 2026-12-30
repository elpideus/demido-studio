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
    expect(standing(now({ problem: 'GitHub did not answer.' })).title).toBe('The last try did not work')
    expect(standing(now({ offered, answering: true })).text).toContain('is let finish first')
    expect(standing(now({ before: { version: '0.0.9', loses_since: null }, installing: { version: '0.0.9', step: 'waiting', done: 0, total: 0 } })).title).toBe('Going back to version 0.0.9')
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

  it('shows the parts it is made with, its own licence first, and finds one by its licence', async () => {
    const part = (name: string, licence: string, texts: number[], more = {}) => ({ name, version: '1.2.0', licence, from: `https://example.test/${name}`, in: ['the core', 'the window'], texts, ...more })
    const notices = { parts: [part('Demido Studio', 'GPL-3.0-or-later', [0], { in: [] }), part('axum', 'MIT', [1]), part('ONNX Runtime', 'MIT', [1, 2], { version: 'in sherpa-onnx 2.0.3' }), part('brotli', 'BSD-3-Clause', [2])], texts: ['The GPL.', 'The MIT licence.', 'The BSD licence.'] }
    const real = globalThis.fetch
    vi.stubGlobal('fetch', (url: string, ...rest: []) => (url === './notices.json' ? Promise.resolve(new Response(JSON.stringify(notices), { headers: { 'content-type': 'application/json' } })) : real(url, ...rest)))
    try {
      await show(now(), '/about')
      await press(screen.getByRole('button', { name: 'Read them' }))
      expect(screen.getByText('The GPL.')).toBeTruthy()
      expect(screen.getByText(/made with 3 parts that other people wrote/)).toBeTruthy()
      await act(async () => { fireEvent.change(screen.getByRole('searchbox', { name: 'Search the parts' }), { target: { value: 'mit window' } }) }); await settle(20)
      expect(screen.queryByText('brotli')).toBeNull()
      await press(screen.getByText('ONNX Runtime'))
      expect([screen.queryByText('The GPL.'), Boolean(screen.getByText('The MIT licence.')), Boolean(screen.getByText('The BSD licence.'))]).toEqual([null, true, true])
      expect(screen.getByText('The core and the window')).toBeTruthy()
      expect(screen.getByRole('link', { name: 'Its page' }).getAttribute('href')).toBe('https://example.test/ONNX Runtime')
    } finally { vi.unstubAllGlobals() }
  })
  it('lets the paragraphs of a licence flow, and keeps what begins on a line of its own there', async () => {
    const { flowing } = await import('@/features/updates/made-with')
    expect(flowing('                    THE LICENSE\n                  Version 3, 2007\n\n  Permission is hereby granted, free of charge, to any person\nobtaining a copy of this software.\n\nCopyright (c) 2014 The people who made it, and all others\nCopyright (c) 2020 Ada\n   (a) You must give any other recipients of the Work or\n       Derivative Works a copy; and\n   (b) You must say so.'))
      .toBe('THE LICENSE\nVersion 3, 2007\n\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software.\n\nCopyright (c) 2014 The people who made it, and all others\nCopyright (c) 2020 Ada\n(a) You must give any other recipients of the Work or Derivative Works a copy; and\n(b) You must say so.')
  })
  it('says how to gather the licences where the window was built without them', async () => {
    const real = globalThis.fetch
    vi.stubGlobal('fetch', (url: string, ...rest: []) => (url === './notices.json' ? Promise.resolve(new Response('<!doctype html>', { headers: { 'content-type': 'text/html' } })) : real(url, ...rest)))
    try {
      await show(now(), '/made-with')
      expect(screen.getByText('node scripts/notices.mjs')).toBeTruthy()
    } finally { vi.unstubAllGlobals() }
  })
  it('installs what is offered with one button, and shows how far it is', async () => {
    core.reply('POST', /^\/updates\/install$/, () => now({ offered, installing: { version: '0.2.0', step: 'downloading', done: 1, total: 4 } }))
    await show(now({ offered }))
    await press(screen.getByRole('button', { name: 'Install and start again' }))
    expect(core.all('POST', /install/)).toHaveLength(1)
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('25')
    expect(screen.queryByRole('button', { name: 'Install and start again' })).toBeNull()
  })
  it('lets what is being answered finish, unless the person will not wait', async () => {
    const waiting = now({ offered, answering: true, installing: { version: offered.version, step: 'waiting', done: 0, total: 0 } })
    core.reply('POST', /^\/updates\/install$/, () => waiting)
    await show(now({ offered, answering: true }))
    await press(screen.getByRole('button', { name: 'Install and start again' }))
    expect(core.last('POST', /install/).body).toEqual({ now: false })
    expect(screen.getByText('Waiting for what is being answered…')).toBeTruthy()
    await press(screen.getByRole('button', { name: 'Do not wait' }))
    expect(core.last('POST', /install/).body).toEqual({ now: true })
  })
  it('goes back to the version before, and says first what that loses', async () => {
    core.reply('POST', /^\/updates\/back$/, () => now({ before: { version: '0.0.9', loses_since: 5 }, installing: { version: '0.0.9', step: 'waiting', done: 0, total: 0 } }))
    await show(now({ before: { version: '0.0.9', loses_since: Date.UTC(2026, 11, 20, 12) } }))
    await press(screen.getByRole('button', { name: 'Go back…' }))
    expect(screen.getByRole('dialog').textContent).toContain('20 December 2026')
    expect(core.all('POST', /back/)).toHaveLength(0)
    await press(screen.getByRole('button', { name: 'Go back' }))
    expect(core.last('POST', /back/).body).toEqual({ now: false })
    expect(screen.getByText('Going back to version 0.0.9')).toBeTruthy()
    await press(screen.getByRole('button', { name: 'Do not wait' }))
    expect(core.last('POST', /back/).body).toEqual({ now: true })
  })
  it('says wherever one is that the version before is back', async () => {
    const { useCore } = await import('@/data/core')
    const { useToasts } = await import('@/data/toasts')
    const Window = () => { useCore(); return null }
    render(<Window />)
    await show(now())
    act(() => core.news.opens())
    act(() => core.news.tells('updates.went_back', null, { version: '0.2.0+4f1c2aa', problem: 'A library is missing.', kept: null }, 1))
    await settle(20)
    expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['Version 0.2.0 did not come up, and the version before is back. Updates says why.'])
  })
  it('keeps why the new version did not come up', async () => {
    await show(now({ checked_at: null, problem: 'Version 0.2.0 did not come up: a library is missing. Version 0.1.0 is back.' }))
    expect(screen.getByText(/a library is missing/)).toBeTruthy()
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
    expect(screen.getByText(/^GPL-3.0-or-later/)).toBeTruthy()
  })
})
