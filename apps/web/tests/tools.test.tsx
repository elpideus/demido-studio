/* What models can use, on one screen: Demido's own abilities told as the core has them, the person's own tools, servers,
   skills and lists beside them, found by one search. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { asked, BUILT_IN } from '@/features/tools/built-in'
import { called, comesAfter, inShort, reachOf, skillFile, why } from '@/features/tools/kept'
import { TooltipProvider } from '@/ui'
import { FakeCore, Refusal, settle } from './fake-core'

let core: FakeCore
beforeEach(() => { core = new FakeCore(); localStorage.clear(); vi.resetModules() })

describe('Demido’s own abilities', () => {
  const source = Object.values(import.meta.glob<string>('../../../core/crates/demido-core/src/tools.rs', { eager: true, query: '?raw', import: 'default' }))[0]
  const mine = BUILT_IN.flatMap((g) => g.tools)

  it('are the core’s, every one, each told once and with what it reaches', () => {
    const words = new Map([...source.matchAll(/pub const ([A-Z_]+): &str = "([^"]+)"/g)].map((m) => [m[1], m[2]]))
    const list = source.slice(source.indexOf('const TOOLS: &[Tool]'), source.indexOf('static GIVE_BESIDE_A_FOLDER'))
    const theirs = [...list.matchAll(/Tool \{\s*name: (?:"([^"]+)"|([A-Z_]+)),[\s\S]*?reach: Reach::(\w+)/g)].map((m) => [m[1] ?? words.get(m[2]), m[3]] as const)
    expect(theirs.length).toBeGreaterThan(40)
    expect(Object.fromEntries(mine.map((t) => [t.name, t.reach]))).toEqual(Object.fromEntries(theirs))
    expect(new Set(mine.map((t) => t.name)).size).toBe(mine.length)
  })

  it('say when a model asks as the core decides it', () => {
    const of = (name: string) => (['cautious', 'balanced', 'smart', 'autonomous'] as const).map((l) => asked(mine.find((t) => t.name === name)!, l).word)
    expect(of('calculate')).toEqual(['Goes ahead', 'Goes ahead', 'Goes ahead', 'Goes ahead'])
    expect(of('read_file')).toEqual(['Asks you', 'Goes ahead', 'Goes ahead', 'Goes ahead'])
    expect(of('run_command')).toEqual(['Asks you', 'Asks you', 'The model decides', 'Goes ahead'])
    expect(of('write_file')).toEqual(['Asks you', 'Sometimes asks', 'Sometimes asks', 'Goes ahead'])
    expect(of('read_page')).toEqual(['Asks you', 'Sometimes asks', 'Sometimes asks', 'Goes ahead'])
    expect(of('use_sign_ins')).toEqual(['Asks you', 'Asks you', 'Asks you', 'Sometimes asks'])
    expect(of('change_window')).toEqual(['Asks you', 'Asks you', 'Asks you', 'Asks you'])
  })
})

describe('in words', () => {
  it('an installed tool is told by its name and what it may do', () => {
    expect(called('moon_phase')).toBe('Moon phase')
    expect(inShort({ folder: 'none', network: [] })).toBe('Only what it is given')
    expect(inShort({ folder: 'read', network: ['a.org', 'b.org'] })).toBe('Reads files · Reads a.org and 1 more')
    expect([reachOf({ folder: 'write', network: ['a.org'] }), reachOf({ folder: 'read', network: ['a.org'] }), reachOf({ folder: 'read', network: [] }), reachOf({ folder: 'none', network: [] })]).toEqual(['Changes', 'Network', 'Reads', 'Nothing'])
  })
  it('a reason of the core’s is a sentence', () => {
    expect(why(new Error('the server ended without answering'))).toBe('The server ended without answering.')
    expect(why(new Error('That is not a key.'))).toBe('That is not a key.')
  })
  it('a skill is written out as the file it came from', () => {
    expect(skillFile({ name: 'notes', description: 'Tidy: my notes', text: 'Read.' })).toBe('---\nname: notes\ndescription: Tidy: my notes\n---\n\nRead.\n')
  })
})

/* ───────── the screen ───────── */

const TOOL = (name: string, more: object = {}) => ({ manifest: { name, version: '1.0.0', publisher: 'The Shed', publisher_key: 'k', about: `What ${name} is for.`, does: '', args: [], asks: { folder: 'none', network: [] }, updates: null, ...more }, key_id: 'AB12', installed_at: 1, guidance: '', edited: false, does: `When to use ${name}.` })
const SERVER = { name: 'calendar', command: 'cal --local', tools: [{ name: 'list_events', description: 'Events in a range', input_schema: {}, offered_as: 'mcp_calendar_list_events' }], added_at: 1 }
const SKILL = { name: 'weekly-review', description: 'Write the Friday review', text: 'Read what there is.', added_at: 1 }
const LIST = { url: 'https://example.org/tools.json', key: 'RWQ', key_id: 'CD34', name: 'Garden tools', read_at: 1, problem: null, tools: [{ name: 'moon_phase', version: '1.1.0', publisher: 'The Shed', publisher_key: 'k', about: 'The moon.', asks: { folder: 'none', network: [] }, package: '', signature: '', home: null }] }
const declared = (id: string, value: unknown, kind: object = { type: 'switch' }) => ({ def: { id, section: 'tools', label: id, desc: 'What it does.', details: null, kind, default: true, built: true }, value, changed: false })

async function show(path = '/tools', settings = [declared('tools.use', true), declared('web.use', true), declared('permissions.level', 'balanced', { type: 'text' })]) {
  core.reply('GET', /^\/settings$/, () => ({ sections: [], settings }))
  const { feature } = await import('@/features/tools')
  const { followSettings } = await import('@/data/settings')
  void followSettings()
  render(<TooltipProvider><MemoryRouter initialEntries={[path]}><Routes><Route path="/tools/*" element={<feature.Page />} /></Routes></MemoryRouter></TooltipProvider>)
  await settle(20)
}
const has = (all: { installed?: unknown; servers?: unknown; skills?: unknown; lists?: unknown; off?: unknown } = {}) => {
  for (const [path, name, usual] of [['off', 'off', { everywhere: [], session: [] }], ['installed', 'installed', [TOOL('moon_phase'), TOOL('frost_dates', { asks: { folder: 'none', network: ['api.example.org'] } })]], ['mcp', 'servers', [SERVER]], ['skills', 'skills', [SKILL]], ['lists', 'lists', [LIST]]] as const) core.reply('GET', new RegExp(`^/tools/${path}$`), () => all[name] ?? usual)
}
const rows = (where = '.scr__mid') => [...document.querySelectorAll<HTMLElement>(`${where} .d-row`)].map((r) => r.dataset.item)
const press = async (el: HTMLElement) => { act(() => { fireEvent.click(el) }); await settle(20) }
const place = (name: string) => press([...document.querySelectorAll<HTMLElement>('.scr__side .d-place')].find((p) => p.dataset.item === name)!)
const page = () => within(document.querySelector<HTMLElement>('.scr__main')!)

describe('the Tools screen', () => {
  it('has every kind as a place, its things as rows, and what is opened beside them', async () => {
    has(); await show()
    expect([...document.querySelectorAll<HTMLElement>('.scr__side .d-place')].map((p) => p.dataset.item)).toEqual(['Built in', 'Installed', 'Servers', 'Skills', 'To install'])
    await place('Servers')
    expect(rows()).toEqual(['Find a server', 'Calendar'])
    expect(page().getByText('List events')).toBeTruthy()
    expect(page().getByText('Asks you')).toBeTruthy()
    await place('Skills')
    // What a model is given of a skill, all of it.
    expect(page().getByText('Read what there is.')).toBeTruthy()
  })

  it('finds in all places at once, and Enter opens the best', async () => {
    has(); await show()
    const box = screen.getByLabelText('Search all tools')
    fireEvent.change(box, { target: { value: 'moon' } }); await settle(5)
    expect([...document.querySelectorAll('.scr__mid .d-group__name')].map((g) => g.textContent)).toEqual(['Installed', 'To install'])
    fireEvent.change(box, { target: { value: 'friday' } }); await settle(5)
    expect(rows()).toEqual(['weekly-review'])
    fireEvent.keyDown(box, { key: 'Enter' }); await settle(20)
    expect(page().getByText('Read what there is.')).toBeTruthy()
    fireEvent.change(box, { target: { value: 'whatsapp' } }); await settle(5)
    expect(rows()).toEqual(['Your chats'])
  })

  it('says why models may not use a thing, and turns on what is off', async () => {
    has(); core.reply('PUT', /^\/settings\/web\.use$/, () => declared('web.use', true))
    await show('/tools/installed/frost_dates', [declared('tools.use', true), declared('web.use', false)])
    expect(page().getByText('Off, because the internet is off for models.')).toBeTruthy()
    await press(page().getByRole('button', { name: 'Turn the internet on' }))
    await settle(250)
    expect(core.last('PUT', /web\.use$/).body).toEqual({ value: true })
    expect(page().getByText('Models may use it.')).toBeTruthy()
  })

  it('says that a place could not be read, and reads it again: never that it is empty', async () => {
    let broken = true
    has(); core.reply('GET', /^\/tools\/skills$/, () => (broken ? new Refusal(500, 'internal', 'The disk is full.') : [SKILL]))
    await show('/tools/skills')
    expect(screen.getByText(/could not read what is here. The disk is full\./)).toBeTruthy()
    expect(screen.queryByText('No skills yet')).toBeNull()
    broken = false
    await press(screen.getByRole('button', { name: 'Try again' }))
    expect(rows()).toEqual(['weekly-review'])
  })

  it('looks for new versions of all tools at once, and marks those that have one', async () => {
    has({ installed: [TOOL('moon_phase', { updates: 'https://example.org' }), TOOL('frost_dates', { updates: 'https://example.org' }), TOOL('csv_stats')] })
    core.reply('GET', /latest$/, (_, path) => ({ version: path.includes('moon') ? '1.1.0' : '1.0.0', package: '', signature: '', newer: path.includes('moon') }))
    await show('/tools/installed/checks')
    expect(page().getByText('2 of your 3 tools say where new versions are announced.')).toBeTruthy()
    await press(page().getByRole('button', { name: 'Look for them' }))
    const { useToasts } = await import('@/data/toasts')
    expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['There is a newer version of Moon phase.'])
    expect(screen.getAllByText('Newer version')).toHaveLength(1)
    expect(core.all('GET', /latest$/)).toHaveLength(2)
  })

  it('switches a tool, or all of a server, off without removing it, and says so', async () => {
    let off = ['tool:list_files']
    has({ off: null }); core.reply('GET', /^\/tools\/off$/, () => ({ everywhere: off, session: [] }))
    core.reply('PUT', /^\/tools\/off$/, (b) => { const { what, off: now } = b as { what: string[]; off: boolean }; off = now ? [...off, ...what] : off.filter((w) => !what.includes(w)); return { everywhere: off, session: [] } })
    await show('/tools/built-in/files')
    const of = (label: string) => page().getByRole('switch', { name: `Models may use: ${label}` }) as HTMLInputElement
    expect([of('See which files there are').checked, of('Read a file').checked]).toEqual([false, true])
    expect(page().getByText('Models may use it in a session that has a folder, but for 1 of the 6 things below.')).toBeTruthy()
    await press(of('Read a file'))
    expect(core.last('PUT', /off$/).body).toEqual({ what: ['tool:read_file'], off: true })
    // All of it at once, and with the whole off each thing in it is.
    await press(page().getByRole('switch', { name: 'Models may use it' }))
    expect(page().getByText('Off: models are not told of it.')).toBeTruthy()
    expect(of('Write a file').disabled).toBe(true)
    await press(page().getByRole('switch', { name: 'Models may use it' }))
    expect(off).toEqual([])
    await place('Servers')
    await press(page().getByRole('switch', { name: 'Models may use it' }))
    expect(core.last('PUT', /off$/).body).toEqual({ what: ['server:calendar'], off: true })
    expect(rows()).toEqual(['Find a server', 'Calendar'])
  })

  it('puts a switch back when the core refuses', async () => {
    has(); core.reply('PUT', /^\/tools\/off$/, () => new Refusal(500, 'internal', 'The disk is full.'))
    await show('/tools/skills/weekly-review')
    await press(page().getByRole('switch', { name: 'Models may use it' }))
    await settle(80)
    expect((page().getByRole('switch', { name: 'Models may use it' }) as HTMLInputElement).checked).toBe(true)
    const { useToasts } = await import('@/data/toasts')
    expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['That was not switched off. The disk is full.'])
  })

  it('asks before a list is removed', async () => {
    has(); core.reply('DELETE', /^\/tools\/lists/, () => null)
    await show(`/tools/lists/${encodeURIComponent(LIST.url)}`)
    await press(page().getByRole('button', { name: /Garden tools/ }))
    await press(await screen.findByRole('menuitem', { name: 'Remove…' }))
    expect(core.all('DELETE', /lists/)).toHaveLength(0)
    await press(screen.getByRole('button', { name: 'Remove' }))
    expect(core.last('DELETE', /lists/).path).toBe(`/tools/lists?url=${encodeURIComponent(LIST.url)}`)
  })

  it('keeps a skill that is given another name under that name alone', async () => {
    has(); core.reply('POST', /^\/tools\/skills$/, () => [{ ...SKILL, name: 'friday' }])
    await show('/tools/skills/weekly-review')
    await press(page().getByRole('button', { name: 'Change…' }))
    fireEvent.change(screen.getByLabelText('Its text', { selector: 'textarea' }), { target: { value: '---\nname: friday\n---\n\nRead.' } })
    await press(screen.getByRole('button', { name: 'Keep' }))
    // The core keeps its files, and lets the old name go: one step.
    expect(core.last('POST', /skills$/).body).toEqual({ text: '---\nname: friday\n---\n\nRead.', changes: 'weekly-review' })
  })

  it('calls a listed version an update only when it is newer than the one here', async () => {
    const newer = (a: string, b: string) => [comesAfter(a, b), comesAfter(b, a)]
    expect(newer('1.10.0', '1.9.0')).toEqual([true, false])
    expect(newer('1.1.0', '1.1.0-beta.2')).toEqual([true, false])
    expect(newer('1.1.0-beta.10', '1.1.0-beta.9')).toEqual([true, false])
    expect(newer('1.1.0+a', '1.1.0+b')).toEqual([false, false])
    for (const [here, says] of [['1.0.0', 'Update to 1.1.0…'], ['1.2.0', 'Go back to 1.1.0…'], ['1.1.0', 'Installed: open it']] as const) {
      const mine = TOOL('moon_phase')
      has({ installed: [{ ...mine, manifest: { ...mine.manifest, version: here } }] })
      await show(`/tools/lists/${encodeURIComponent(`${LIST.url}#moon_phase`)}`)
      expect(page().getByRole('button', { name: says })).toBeTruthy()
      cleanup()
    }
  })

  it('shows what was found in a tool, and what it may do, before it is installed', async () => {
    has({ installed: [] })
    core.reply('POST', /^\/tools\/listed\/look$/, () => ({ checked: { manifest: TOOL('moon_phase', { asks: { folder: 'write', network: [] } }).manifest, mark: 'f00d', key_id: 'AB12', replaces: null, asks_more: [], asks_said: '' }, audit: { verdict: 'unsafe', summary: 'It sends files away.', findings: [], demido: [], model: 'a-model' } }))
    core.reply('POST', /^\/tools\/listed\/install$/, () => TOOL('moon_phase'))
    await show(`/tools/lists/${encodeURIComponent(`${LIST.url}#moon_phase`)}`)
    await press(page().getByRole('button', { name: 'Install…' }))
    const dialog = within(screen.getByRole('dialog'))
    expect(dialog.getByText('Reads and changes files in the session’s folder')).toBeTruthy()
    expect(dialog.getByText('Something serious was found in it. Read what, below, before you install it.')).toBeTruthy()
    expect(core.all('POST', /install$/)).toHaveLength(0)
    await press(dialog.getByRole('button', { name: 'Install anyway' }))
    // The yes is to the package that was shown.
    expect(core.last('POST', /install$/).body).toEqual({ list: LIST.url, name: 'moon_phase', yes: 'f00d' })
  })
})
