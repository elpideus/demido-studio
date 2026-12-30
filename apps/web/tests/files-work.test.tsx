/* What is done with files in the window: asked before anything is written over, undone, sent from this computer, looked for in what
   is written, and carried from one folder to the one beside it. The core is made up (tests/fake-core.ts). */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { look } from '@/data/core'
import { useWork, watchWork } from '@/data/files'
import { readPlaces, type Place } from '@/data/places'
import { useDrafts, type FolderEntry } from '@/data/session-files'
import { setSetting } from '@/data/settings'
import { useToasts } from '@/data/toasts'
import { feature } from '@/features/files'
import { treeOf } from '@/features/files/archive'
import { NameIt } from '@/features/files/ask'
import { entryAt, seen } from '@/features/files/kinds'
import { besideIt, partsOf, targetOf } from '@/features/files/linked'
import { wordsOf } from '@/features/files/listing'
import { bring, putFiles, puttingOf, renameAll } from '@/features/files/ops'
import { Questions } from '@/features/files/questions'
import { useDone } from '@/features/files/undo'
import { typedPath } from '@/features/files/way'
import { leftOf } from '@/features/files/work'
import { FakeCore, FakeSocket, Refusal, settle, TextFile } from './fake-core'

let core: FakeCore
let n = 0, id = ''
const where = () => `place:${id}`
const file = (path: string, more: Partial<FolderEntry> = {}): FolderEntry => ({ ...entryAt(path), size: 10, modified: 1, ...more })
const folder = (path: string) => ({ ...entryAt(path), kind: 'folder', shown_as: null, size: 0 }) as FolderEntry
const thing = (path: string, kind: 'file' | 'folder' = 'file') => ({ where: where(), path, name: path.split('/').at(-1)!, kind, shown_as: null })
const says = () => useToasts.getState().toasts.map((t) => t.text).join(' ')
const LINKS = { links_updated: 0, links_left: 0, links_failed: [] }
const none = { entries: [], moves: [], there: [], there_more: 0, skipped: 0, failed: [], stopped: false, undo: null, ...LINKS }
const clash = (path: string) => ({ path, from: { place: id, path }, new: file(path, { size: 5 }), old: file(path, { size: 9 }) })

beforeEach(() => {
  id = `w${++n}`
  core = new FakeCore()
  localStorage.removeItem('demido.files.beside')
  useToasts.setState({ toasts: [] })
  useDrafts.setState({ drafts: {} })
  useDone.setState({ done: [], undone: [] })
  useWork.setState({ list: [] })
})

describe('something else has the name', () => {
  it('is asked about before anything is done, one by one or for all', async () => {
    render(<Questions />)
    const asked: unknown[] = []
    core.reply('POST', /files\/bring/, (b) => { asked.push(b); return asked.length === 1 ? { ...none, there: [clash('old/a.md'), clash('old/b.md')] } : { ...none, entries: [{ place: id, entry: file('old/a copy.md') }], undo: 'u' } })
    let over = false
    void bring([thing('a.md'), thing('b.md')], where(), 'old', false, 'old').then(() => { over = true })
    await settle(30)
    expect(over).toBe(false)
    const box = screen.getByRole('dialog')
    expect(box.textContent).toContain('a.md')
    fireEvent.click(within(box).getByRole('switch')); await settle()
    fireEvent.click(within(box).getByRole('button', { name: /Keep both/ })); await settle(30)
    expect(over).toBe(true)
    expect(asked[1]).toMatchObject({ rest: 'both', copy: false })
  })
  it('leaves all as it was when the person thinks better of it', async () => {
    render(<Questions />)
    core.reply('POST', /files\/bring/, () => ({ ...none, there: [clash('old/a.md')] }))
    const done = bring([thing('a.md')], where(), 'old', false, 'old'); await settle(30)
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' }); await settle(30)
    await done
    expect(core.all('POST', /files\/bring/)).toHaveLength(1)
    expect(says()).toBe('')
  })
})

describe('many renamed at once', () => {
  it('get a number each, pass over a name that is taken, and are undone together', async () => {
    core.reply('POST', /move/, (b) => { const to = (b as { to: string }).to; return to === 'Hill 2.jpg' ? new Refusal(409, 'busy', 'There is one.') : { entry: file(to), undo: `u-${to}`, ...LINKS } })
    await renameAll(where(), [file('x.jpg'), file('y.jpg')], 'Hill')
    expect(core.all('POST', /move/).map((a) => (a.body as { to: string }).to)).toEqual(['Hill 1.jpg', 'Hill 2.jpg', 'Hill 3.jpg'])
    expect(useDone.getState().done.at(-1)!.ids).toEqual(['u-Hill 1.jpg', 'u-Hill 3.jpg'])
  })
})

/* ───────── from this computer ───────── */

class Sent {
  static all: Sent[] = []
  status = 0
  responseText = ''
  url = ''
  upload: { onprogress: ((e: { loaded: number }) => void) | null } = { onprogress: null }
  onload: (() => void) | null = null
  onerror: (() => void) | null = null
  onloadend: (() => void) | null = null
  aborted = false
  open(_: string, url: string) { this.url = url }
  setRequestHeader() {}
  send() { Sent.all.push(this) }
  abort() { this.aborted = true }
  async answers(status: number, said: unknown) { this.status = status; this.responseText = JSON.stringify(said); this.onload?.(); this.onloadend?.(); await settle(5) }
}
describe('files put there from this computer', () => {
  beforeEach(() => { Sent.all = []; vi.stubGlobal('XMLHttpRequest', Sent); core.reply('POST', /files\/there/, () => []) })
  it('tell how far they are, and are undone together', async () => {
    const done = putFiles([new File(['12345'], 'one.txt'), new File(['12345'], 'two.txt')], where(), 'in', 'in'); await settle(10)
    // By a name of its own that the core takes.
    for (const x of Sent.all) expect(new URLSearchParams(x.url.slice(x.url.indexOf('?'))).get('work')).toMatch(/^[a-zA-Z0-9-]{1,64}$/)
    expect(Sent.all.map((x) => decodeURIComponent(x.url))).toEqual([expect.stringContaining('path=in/one.txt'), expect.stringContaining('path=in/two.txt')])
    await act(async () => Sent.all[0]!.upload.onprogress!({ loaded: 3 }))
    // The core tells of each file it takes in: that is the same upload, not another.
    watchWork(); await settle(20)
    const part = new URLSearchParams(Sent.all[0]!.url.slice(Sent.all[0]!.url.indexOf('?'))).get('work')!
    await act(async () => { FakeSocket.made.at(-1)?.tells('files.work', null, { id: part, what: 'upload', name: 'one.txt', done: 1, all: 5, things_done: 0, things: 1, since: 1 }); FakeSocket.made.at(-1)?.tells('files.work', null, { id: 'another-1', what: 'copy', name: 'x', done: 1, all: 5, things_done: 0, things: 1, since: 1 }) }); await settle(10)
    expect(useWork.getState().list).toMatchObject([{ what: 'upload', name: 'one.txt', done: 3, all: 10, things: 2 }, { id: 'another-1' }])
    useWork.setState((s) => ({ list: s.list.filter((w) => w.id !== 'another-1') }))
    await Sent.all[0]!.answers(200, { entry: file('in/one.txt'), undo: 'same' })
    // The one that is named is one that still goes.
    expect(useWork.getState().list).toMatchObject([{ name: 'two.txt', things_done: 1 }])
    await Sent.all[1]!.answers(200, { entry: file('in/two.txt'), undo: 'same' })
    await done
    expect(useWork.getState().list).toEqual([])
    expect(useDone.getState().done.at(-1)!.ids).toEqual(['same'])
  })
  it('stop when they are stopped, and say what is there', async () => {
    const done = putFiles([1, 2, 3, 4].map((i) => new File(['12345'], `${i}.txt`)), where(), '', 'Allotment'); await settle(10)
    await Sent.all[0]!.answers(200, { entry: file('1.txt'), undo: 'u' })
    act(() => useWork.getState().list[0]!.stop!()); await settle(10)
    await done
    expect(Sent.all.filter((x) => x.aborted).length).toBeGreaterThan(0)
    expect(says()).toContain('Stopped. 1 of 4 files is in Allotment.')
  })
  it('are asked about first when one is there already, and what is skipped is not sent', async () => {
    render(<Questions />)
    core.reply('POST', /files\/there/, () => [file('one.txt')])
    const done = putFiles([new File(['1'], 'one.txt'), new File(['2'], 'two.txt')], where(), '', 'Allotment'); await settle(30)
    expect(Sent.all).toEqual([])
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: /Skip/ })); await settle(30)
    expect(Sent.all.map((x) => /path=([^&]+)/.exec(x.url)![1])).toEqual(['two.txt'])
    await Sent.all[0]!.answers(200, { entry: file('two.txt'), undo: 'u' })
    await done
  })
})

describe('a folder of this computer that is let go here', () => {
  const lone = (name: string) => ({ isFile: true, name, file: (ok: (f: File) => void) => ok(new File(['1'], name)) })
  const shut = (name: string) => ({ isFile: false, name, createReader: () => ({ readEntries: (_: unknown, bad: (e: Error) => void) => bad(new Error('no')) }) })
  const of = (name: string, all: unknown[]) => ({ isFile: false, name, createReader: () => { let given = false; return { readEntries: (ok: (e: unknown[]) => void) => { ok(given ? [] : all); given = true } } } })
  it('comes whole but for what cannot be read, and that is said', async () => {
    Sent.all = []
    vi.stubGlobal('XMLHttpRequest', Sent)
    core.reply('POST', /files\/there/, () => [])
    const items = [{ kind: 'file', getAsFile: () => null, webkitGetAsEntry: () => of('trip', [lone('a.txt'), shut('private'), lone('b.txt')]) }]
    const put = await puttingOf({ items, files: [] } as unknown as DataTransfer)
    expect(put.filter((p) => p.file).map((p) => p.path)).toEqual(['trip/a.txt', 'trip/b.txt'])
    const done = putFiles(put, where(), '', 'Allotment'); await settle(30)
    for (const x of Sent.all) await x.answers(200, { entry: file('trip/x.txt'), undo: 'u' })
    await done
    expect(says()).toContain('private')
    expect(core.all('POST', /files$/)).toEqual([])
  })
})

describe('how long it still takes', () => {
  it('is not guessed at the beginning', () => {
    expect(leftOf({ done: 1, all: 100, things_done: 0, things: 1, since: 0 }, 1000)).toBe('')
    expect(leftOf({ done: 50, all: 100, things_done: 0, things: 1, since: 0 }, 120_000)).toMatch(/^about 2/)
    expect(leftOf({ done: 99, all: 100, things_done: 0, things: 1, since: 0 }, 10_000)).toBe('a few seconds left')
  })
})

/* ───────── names, paths, links ───────── */

describe('a name that is hard to read', () => {
  it('is shown so that nothing in it is hidden', () => {
    expect(seen('two\nlines')).not.toContain('\n')
    expect(seen('photo\u202Egnp.exe')).not.toContain('\u202E')
    expect(seen('plain.md')).toBe('plain.md')
  })
})
describe('a typed path', () => {
  const place = (pid: string, path: string) => ({ id: pid, path, name: pid, kind: 'folder', missing: false }) as Place
  const places = [place('home', '/home/a'), place('work', '/home/a/work')], now = { where: 'place:home', path: 'letters' }
  it('is in the place nearest to it, or goes from where one is', () => {
    expect(typedPath('/home/a/work/plans', places, now, '/home/a')).toEqual({ where: 'place:work', path: 'plans' })
    expect(typedPath('/home/a/worked', places, now, '/home/a')).toEqual({ where: 'place:home', path: 'worked' })
    expect(typedPath('~/work', places, now, '/home/a')).toEqual({ where: 'place:work', path: '' })
    expect(typedPath('../photos', places, now, '/home/a')).toEqual({ where: 'place:home', path: 'photos' })
    expect(typedPath('/etc/passwd', places, now, '/home/a')).toBeNull()
    expect(typedPath('"C:\\Users\\A\\x"', [place('c', 'C:\\Users\\a')], now, null)).toEqual({ where: 'place:c', path: 'x' })
  })
})
describe('links in a text', () => {
  it('are told from addresses of the web, and never lead out of the place', () => {
    expect(targetOf('https://example.org/a.md')).toBeNull()
    expect(targetOf('A%20note.md#Rows')).toMatchObject({ target: 'A note.md', anchor: 'Rows' })
    expect(besideIt('notes/a.md', '../b.md')).toBe('b.md')
    expect(besideIt('notes/a.md', '../../b.md')).toBeNull()
  })
  it('between notes become links, but not in code, and a picture in its own line is one', () => {
    const [words, picture] = partsOf('See [[Beds#North|the beds]] and `[[not this]]`.\n![[hill.png|200]]')
    expect((words as { text: string }).text).toContain('[the beds](?note=Beds#North)')
    expect((words as { text: string }).text).toContain('`[[not this]]`')
    expect(picture).toMatchObject({ picture: { target: 'hill.png' }, wide: 200 })
  })
})
describe('what is looked for', () => {
  it('is words, and a phrase in quotes, without those it must not have', () => expect(wordsOf('Red "two words" -not')).toEqual(['red', 'two words']))
})
describe('what is in an archive', () => {
  it('is a tree, also where no folder is named for itself', () => {
    const rows = treeOf([{ path: 'a/b/c.txt', folder: false, size: 1, modified: null }, { path: 'top.txt', folder: false, size: 1, modified: null }], new Set(['a', 'a/b']))
    expect(rows.map((r) => [r.key, r.depth])).toEqual([['a', 0], ['a/b', 1], ['a/b/c.txt', 2], ['top.txt', 0]])
  })
})

/* ───────── the window ───────── */

const Page = feature.Page
const listed = (entries: FolderEntry[]) => ({ entries, more: 0, count: entries.length, mark: `m${entries.length}`, same: false })
const show = async () => {
  core.reply('GET', /^\/places$/, () => ({ places: [{ id, kind: 'folder', name: 'Allotment', path: '/home/a/allotment', own: false, keep_in_step: null, obsidian: false, missing: false, created_at: 1 }], home: '/home/a', here: true }))
  core.reply('GET', /files\?/, (_, path) => listed(/path=beds/.test(path) ? [file('beds/leeks.md')] : [folder('beds'), file('plan.txt')]))
  core.reply('GET', /files\/work/, () => [])
  core.reply('GET', /files\/content/, () => new TextFile('as it was', '"1"'))
  core.reply('GET', /deleted/, () => [])
  core.reply('GET', /sessions/, () => [])
  await look()
  await act(() => readPlaces())
  render(<MemoryRouter initialEntries={[`/files?place=${id}`]}><Routes><Route path="/files/*" element={<Page />} /></Routes></MemoryRouter>)
  await settle(60)
}
const tree = (name = /What is in Allotment/) => screen.getAllByRole('tree', { name })[0]!

describe('undoing by keyboard', () => {
  it('takes back what was done last, and does it again', async () => {
    await show()
    core.reply('POST', /files\/delete/, () => ({ gone: [{ id: 'd', path: 'plan.txt', place: id, at: 1, kind: 'file', size: 1 }], failed: [], too_large: [], stopped: false, undo: 'u1' }))
    core.reply('POST', /files\/undo/, (b) => ({ ...none, undo: `${(b as { ids: string[] }).ids[0]}-back` }))
    fireEvent.click(screen.getByRole('treeitem', { name: 'plan.txt' })); fireEvent.keyDown(tree(), { key: 'Delete' }); await settle(40)
    expect(core.last('POST', /files\/delete/).body).toMatchObject({ things: [{ place: id, path: 'plan.txt' }], for_good: false })
    fireEvent.keyDown(tree(), { key: 'z', ctrlKey: true }); await settle(40)
    expect(core.last('POST', /files\/undo/).body).toMatchObject({ ids: ['u1'] })
    // The notice that offered it has nothing to offer any more.
    expect(useToasts.getState().toasts.filter((x) => !x.leaving).map((x) => x.action?.label)).toEqual(['Do it again'])
    fireEvent.keyDown(tree(), { key: 'y', ctrlKey: true }); await settle(40)
    expect(core.last('POST', /files\/undo/).body).toMatchObject({ ids: ['u1-back'] })
  })
  it('goes on with what is left when it was stopped half way', async () => {
    await show()
    useDone.setState({ done: [{ what: 'much deleted', ids: ['u2'] }], undone: [] })
    core.reply('POST', /files\/undo/, (b) => ((b as { ids: string[] }).ids[0] === 'u2' ? { ...none, stopped: true, undo: 'some', left: 'rest' } : { ...none, undo: 'more' }))
    fireEvent.keyDown(tree(), { key: 'z', ctrlKey: true }); await settle(40)
    expect(useDone.getState()).toMatchObject({ done: [{ ids: ['rest'] }], undone: [{ ids: ['some'] }] })
    fireEvent.keyDown(tree(), { key: 'z', ctrlKey: true }); await settle(40)
    expect(useDone.getState()).toMatchObject({ done: [], undone: [{ ids: ['some'] }, { ids: ['more'] }] })
  })
})

describe('two folders side by side', () => {
  it('come with F3, each with its own way, and things go from one to the other', async () => {
    await show()
    fireEvent.keyDown(tree(), { key: 'F3' }); await settle(40)
    const side = screen.getByRole('region', { name: /Beside it/ })
    fireEvent.doubleClick(within(side).getByRole('treeitem', { name: 'beds' })); await settle(40)
    expect(within(side).getByRole('treeitem', { name: 'leeks.md' })).toBeTruthy()
    // The first one stays where it was.
    expect(within(tree()).getByRole('treeitem', { name: 'plan.txt' })).toBeTruthy()
    core.reply('POST', /files\/bring/, () => none)
    fireEvent.contextMenu(within(tree()).getByRole('treeitem', { name: 'plan.txt' })); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: /To the other side/ })); await settle(30)
    fireEvent.click(screen.getByRole('menuitem', { name: /Move to beds/ })); await settle(30)
    expect(core.last('POST', /files\/bring/).body).toMatchObject({ things: [{ place: id, path: 'plan.txt' }], to_place: id, to_folder: 'beds', copy: false })
  })
})

describe('looking in what is written', () => {
  it('shows each line that has it as it is found, and can be stopped', async () => {
    await show()
    act(() => setSetting('ui.files.within', true))
    let say!: (o: unknown) => void
    core.reply('GET', /files\/search/, () => new ReadableStream({ start: (c) => { say = (o) => c.enqueue(new TextEncoder().encode(`${JSON.stringify(o)}\n`)) } }))
    fireEvent.change(screen.getByRole('searchbox', { name: /Search in Allotment/ }), { target: { value: 'slugs' } }); await settle(260)
    expect(core.last('GET', /files\/search/).path).toContain('q=slugs')
    await act(async () => { say({ found: { entry: file('beds/leeks.md'), by_name: false, lines: [{ line: 7, before: 'no ', hit: 'slugs', after: ' yet' }], matches: 1 } }); say({ looked: { files: 12, folder: 'beds' } }) }); await settle(200)
    expect(screen.getByText('slugs').tagName).toBe('MARK')
    expect(screen.getByRole('status').textContent).toContain('12 files looked at')
    fireEvent.click(screen.getByRole('button', { name: 'Stop' })); await settle(20)
    expect(core.last('GET', /files\/search/).stopped()).toBe(true)
    expect(screen.getByText(/Stopped after 12 files/)).toBeTruthy()
    act(() => setSetting('ui.files.within', undefined))
  })
})

describe('a name that is asked for', () => {
  it('is taken without its ending, ready to be written over', async () => {
    render(<NameIt title="A new file" text="" initial="notes/plan.md" action="Make it" done={async () => null} onClose={() => {}} />)
    await settle(30)
    const box = screen.getByRole('textbox') as HTMLInputElement
    expect([document.activeElement === box, box.value.slice(box.selectionStart!, box.selectionEnd!)]).toEqual([true, 'plan'])
  })
})
