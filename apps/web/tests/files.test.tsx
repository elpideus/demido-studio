/* Files: how its list is gone through and chosen from, and what becomes of the files and
   of what was written in them when they are moved, deleted and put back. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useNavigate, type NavigateFunction } from 'react-router'
import { look } from '@/data/core'
import { draftOf } from '@/data/drafts'
import { readPlaces } from '@/data/places'
import type { CoreSession } from '@/data/real-sessions'
import { draftKey, useDrafts, type FolderEntry } from '@/data/session-files'
import { useToasts } from '@/data/toasts'
import { feature } from '@/features/files'
import { ArtifactView } from '@/features/files/artifact'
import { entryAt, freeName, kindOf, shownAsOf } from '@/features/files/kinds'
import { madeAnew, useMade } from '@/features/files/made'
import { bring, letGoDrafts, remove, writing } from '@/features/files/ops'
import { topOf } from '@/features/files/reading'
import { useDone } from '@/features/files/undo'
import { Rows, useChosen, type TreeRow } from '@/features/files/rows'
import { readTable } from '@/features/files/table'
import { sorted } from '@/features/vault/tree'
import { FakeCore, Refusal, settle, TextFile } from './fake-core'

// The editor itself (CodeMirror) needs a browser that lays text out.
vi.mock('@/features/files/code', () => ({ default: ({ text, onChange }: { text: string; onChange: (t: string) => void }) => <textarea aria-label="Its text" defaultValue={text} onChange={(e) => onChange(e.target.value)} /> }))

const file = (path: string, more: Partial<FolderEntry> = {}): FolderEntry => ({ ...entryAt(path), size: 10, modified: 1, ...more })
const folder = (path: string): FolderEntry => ({ ...entryAt(path), kind: 'folder', shown_as: undefined, size: 0 }) as unknown as FolderEntry
const says = () => useToasts.getState().toasts.map((t) => t.text)
const press = async (label: string) => { await act(async () => useToasts.getState().toasts.find((t) => t.action?.label === label)!.action!.run()); await settle(20) }

describe('the order of the notes', () => {
  it('has folders first, and counts as a person does', () => {
    const list = [file('Day 10.md'), file('day 2.md'), folder('Zinnias'), file('Éclairs.md'), folder('apples')]
    expect(sorted(list, { by: 'name', down: false }).map((e) => e.name)).toEqual(['apples', 'Zinnias', 'day 2.md', 'Day 10.md', 'Éclairs.md'])
    expect(sorted(list, { by: 'name', down: true }).map((e) => e.name)).toEqual(['Zinnias', 'apples', 'Éclairs.md', 'Day 10.md', 'day 2.md'])
  })
  it('goes by the name where the rest is the same', () => {
    const list = [file('b.txt', { size: 5 }), file('a.txt', { size: 5 }), file('c.txt', { size: 1 })]
    expect(sorted(list, { by: 'size', down: false }).map((e) => e.name)).toEqual(['c.txt', 'a.txt', 'b.txt'])
  })
})

describe('names and kinds', () => {
  it('finds a free name beside one that is taken', () => {
    expect(freeName('plan.md', new Set(['plan.md']))).toBe('plan copy.md')
    expect(freeName('plan.md', new Set(['plan.md', 'plan copy.md']))).toBe('plan copy 2.md')
    expect(freeName('.env', new Set(['.env']))).toBe('.env copy')
    expect(freeName('plan.md', new Set(['plan.md']), '')).toBe('plan 2.md')
  })
  it('knows a file by its name', () => {
    expect(shownAsOf('a/B.MD')).toBe('markdown')
    expect(shownAsOf('hill.jpeg')).toBe('image')
    expect(kindOf(folder('x'))).toBe('Folder')
  })
})

describe('what stands at the top of a Markdown file', () => {
  it('is read as its properties', () => {
    expect(topOf('tags: [garden, open]\ncreated: 2026-01-01\ndone: false\nplot: { row: 2 }')).toEqual([['tags', 'garden, open'], ['created', '2026-01-01'], ['done', 'false'], ['plot', '{"row":2}']])
  })
  it('is left in the text when it is none', () => {
    expect(topOf('A line between two lines drawn across')).toBeNull()
    expect(topOf('a: [')).toBeNull()
  })
})

describe('a table', () => {
  it('keeps commas, lines and quotes that are inside a value', () => {
    expect(readTable('name,said\n"Meera, too","one\ntwo ""three"""\n')).toEqual([['name', 'said'], ['Meera, too', 'one\ntwo "three"']])
  })
  it('sees what stands between the values', () => {
    expect(readTable('a;b\r\n1,5;2\r\n')).toEqual([['a', 'b'], ['1,5', '2']])
    expect(readTable('a\tb\n1\t2', 'x.tsv')).toEqual([['a', 'b'], ['1', '2']])
  })
})

/* ───────── the list ───────── */

const TREE: TreeRow[] = [
  { key: 'beds', name: 'beds', depth: 0, folder: true, open: true }, { key: 'beds/north', name: 'north', depth: 1, folder: false }, { key: 'beds/south', name: 'south', depth: 1, folder: false },
  { key: 'leeks', name: 'leeks', depth: 0, folder: false }, { key: 'lemons', name: 'lemons', depth: 0, folder: false },
]
function Tried({ onOpen = () => {}, onFold = () => {} }: { onOpen?: (r: TreeRow) => void; onFold?: (r: TreeRow, open: boolean) => void }) {
  const chosen = useChosen(TREE.map((r) => r.key))
  return <Rows rows={TREE} label="Tried" chosen={chosen} several draw={(r) => r.name} onOpen={onOpen} onFold={onFold} menu={() => [{ label: 'Open', onSelect: () => {} }]} current="leeks" />
}
const chosenNow = () => screen.getAllByRole('treeitem').filter((r) => r.getAttribute('aria-selected') === 'true').map((r) => r.getAttribute('aria-label'))
const list = () => screen.getByRole('tree', { name: 'Tried' })
const key = (k: string, more = {}) => fireEvent.keyDown(list(), { key: k, ...more })

describe('going through a list with the keyboard', () => {
  it('chooses with the arrows, and more with Shift', () => {
    render(<Tried />)
    key('ArrowDown'); key('ArrowDown')
    expect(chosenNow()).toEqual(['north'])
    key('ArrowDown', { shiftKey: true }); key('ArrowDown', { shiftKey: true })
    expect(chosenNow()).toEqual(['north', 'south', 'leeks'])
    key('ArrowUp', { shiftKey: true })
    expect(chosenNow()).toEqual(['north', 'south'])
    key('End')
    expect(chosenNow()).toEqual(['lemons'])
  })
  it('goes out of a folder, shuts it, and opens what is at the cursor', () => {
    const onOpen = vi.fn(), onFold = vi.fn()
    render(<Tried onOpen={onOpen} onFold={onFold} />)
    key('ArrowDown'); key('ArrowDown'); key('ArrowDown'); key('ArrowLeft')
    expect(chosenNow()).toEqual(['beds'])
    key('ArrowLeft')
    expect(onFold).toHaveBeenCalledWith(TREE[0], false)
    key('Enter')
    expect(onOpen).toHaveBeenCalledWith(TREE[0])
  })
  it('finds a name by its first letters, and the next one by the same letter', () => {
    render(<Tried />)
    key('l'); expect(chosenNow()).toEqual(['leeks'])
    key('l'); expect(chosenNow()).toEqual(['lemons'])
  })
  it('takes the keyboard when the row of what is open is asked for, and begins there', () => {
    render(<Tried />)
    act(() => screen.getByRole('treeitem', { name: 'leeks' }).focus())
    expect(document.activeElement).toBe(list())
    key('ArrowDown')
    expect(chosenNow()).toEqual(['lemons'])
  })
  it('opens the menu of what is at the cursor', async () => {
    render(<Tried />)
    key('End'); key('F10', { shiftKey: true }); await settle()
    expect(screen.getByRole('menuitem', { name: 'Open' })).toBeTruthy()
  })
})

describe('choosing with the mouse', () => {
  it('adds with Ctrl, and takes all between with Shift', () => {
    render(<Tried />)
    fireEvent.click(screen.getByRole('treeitem', { name: 'north' })); fireEvent.click(screen.getByRole('treeitem', { name: 'lemons' }), { ctrlKey: true })
    expect(chosenNow()).toEqual(['north', 'lemons'])
    fireEvent.click(screen.getByRole('treeitem', { name: 'lemons' }), { ctrlKey: true })
    expect(chosenNow()).toEqual(['north'])
    fireEvent.click(screen.getByRole('treeitem', { name: 'north' })); fireEvent.click(screen.getByRole('treeitem', { name: 'leeks' }), { shiftKey: true })
    expect(chosenNow()).toEqual(['north', 'south', 'leeks'])
  })
})

/* ───────── moved, deleted, put back ───────── */

let core: FakeCore
let n = 0
/** A place of its own for each test: what is kept of one is nothing to the next. */
let id = ''
const where = () => `place:${id}`
const kept = (path: string) => useDrafts.getState().drafts[draftKey(where(), path)]?.text
const write = (path: string, text: string) => useDrafts.getState().put(draftKey(where(), path), { text, version: '"1"' })
const thing = (path: string, kind: 'file' | 'folder' = 'file') => ({ where: where(), path, name: path.split('/').at(-1)!, kind, shown_as: shownAsOf(path) })

beforeEach(() => {
  id = `p${++n}`
  core = new FakeCore()
  useToasts.setState({ toasts: [] })
  useDrafts.setState({ drafts: {} })
  useDone.setState({ done: [], undone: [] })
})
const LINKS = { links_updated: 0, links_left: 0, links_failed: [] }
/** What the core says of things it brought: each from one path to another. */
const brought = (moves: [from: string, to: string][], more = {}) => ({ entries: moves.map(([, to]) => ({ place: id, entry: file(to) })), moves: moves.map(([from, to]) => ({ from: { place: id, path: from }, to: { place: id, path: to } })), there: [], there_more: 0, skipped: 0, failed: [], stopped: false, undo: 'u1', ...LINKS, ...more })
const gone = (paths: string[], more = {}) => ({ gone: paths.map((path) => ({ id: path, path, place: id, at: 1, kind: 'file', size: 1 })), failed: [], too_large: [], stopped: false, undo: 'u2', ...more })
const undone = (moves: [string, string][] = [], more = {}) => ({ ...brought(moves), undo: 'u3', ...more })

describe('what is written and not saved', () => {
  it('goes where its file goes, also inside a folder that is moved', async () => {
    core.reply('GET', /files\?/, () => ({ entries: [], more: 0 }))
    core.reply('POST', /files\/bring/, () => brought([['beds', 'old/beds']]))
    write('beds/north.md', 'half a line')
    await bring([thing('beds', 'folder')], where(), 'old', false, 'old')
    expect(kept('beds/north.md')).toBeUndefined()
    expect(kept('old/beds/north.md')).toBe('half a line')
    // And back again when that is undone.
    core.reply('POST', /files\/undo/, () => undone([['old/beds', 'beds']]))
    await press('Undo')
    expect(core.last('POST', /files\/undo/).body).toMatchObject({ ids: ['u1'] })
    expect(kept('beds/north.md')).toBe('half a line')
  })
  it('is taken away with a file that is deleted, and comes back with it', async () => {
    core.reply('POST', /files\/delete/, () => gone(['a.md']))
    core.reply('POST', /files\/undo/, () => undone())
    write('a.md', 'half a line')
    await remove([thing('a.md')])
    expect(kept('a.md')).toBeUndefined()
    expect(says()).toContain('a.md deleted.')
    await press('Undo')
    expect(kept('a.md')).toBe('half a line')
    // Deleted once more, they go away once more.
    await press('Do it again')
    expect(kept('a.md')).toBeUndefined()
  })
  it('stays where it is when its file was not deleted', async () => {
    core.reply('POST', /files\/delete/, () => gone([], { failed: [{ place: id, path: 'a.md', why: 'It is being used.' }], undo: null }))
    write('a.md', 'half a line')
    await remove([thing('a.md')])
    expect(kept('a.md')).toBe('half a line')
    expect(says().join()).toContain('It is being used.')
  })
  it('of another file is left alone', () => {
    write('a.md', 'one'); write('a.md.bak', 'two')
    letGoDrafts(where(), 'a.md')
    expect(kept('a.md')).toBeUndefined()
    expect(kept('a.md.bak')).toBe('two')
  })
  it('is saved before its file is deleted, so that it does not come back by itself', async () => {
    const order: string[] = []
    core.reply('POST', /files\/delete/, () => { order.push('deleted'); return gone(['a.md']) })
    const off = writing(async () => { await new Promise((r) => setTimeout(r, 10)); order.push('saved') })
    await remove([thing('a.md')])
    off()
    expect(order).toEqual(['saved', 'deleted'])
  })
})

describe('what models made', () => {
  it('is listed again when one of its things has a new version', async () => {
    let versions = 2
    core.reply('GET', /artifacts/, () => [{ id: 'a', session_id: 's', name: 'list.md', shown_as: 'markdown', versions, size: 1, updated_at: 1 }])
    const sessions = [{ id: 's', artifacts: 1, updated_at: 1 }] as CoreSession[]
    function Made() { const made = useMade(sessions, true); return <p>{made.of(sessions[0]!)?.map((a) => `${a.name} ${a.versions}`).join() ?? 'not read'}</p> }
    render(<Made />); await settle(20)
    expect(screen.getByText('list.md 2')).toBeTruthy()
    versions = 3
    await act(() => madeAnew('s'))
    expect(screen.getByText('list.md 3')).toBeTruthy()
  })
  it('keeps what was written in one while something else is shown, until it is saved or let go', async () => {
    const versions = [{ n: 1, size: 3, made_at: 1 }]
    core.reply('GET', /artifacts\/a$/, () => ({ artifact: { id: 'a', session_id: 's', name: 'list.txt', shown_as: 'text', versions: 1, size: 3, updated_at: 1 }, versions }))
    core.reply('GET', /artifacts\/a\/versions\/1$/, () => ({ n: 1, size: 3, made_at: 1, text: 'one' }))
    core.reply('POST', /artifacts$/, () => ({ artifact: { id: 'a' }, n: 2 }))
    const open = async () => { const { unmount } = render(<ArtifactView session="s" id="a" folder={null} onPut={() => {}} />); await settle(40); return unmount }
    const box = () => screen.getByLabelText<HTMLTextAreaElement>('Its text')
    const menu = async (name: string) => { fireEvent.click(screen.getByRole('button', { name: /^More for/ })); await settle(20); fireEvent.click(screen.getByRole('menuitem', { name: new RegExp(name) })); await settle(30) }
    let shut = await open()
    await menu('Edit it')
    fireEvent.change(box(), { target: { value: 'one and two' } }); await settle()
    shut()
    shut = await open()
    expect(box().value).toBe('one and two')
    expect(screen.getByText('Not saved')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Save as a new version' })); await settle(30)
    expect(core.last('POST', /artifacts$/).body).toMatchObject({ name: 'list.txt', text: 'one and two' })
    shut()
    // Saved, or let go: nothing of it is left.
    shut = await open()
    expect(box().value).toBe('one')
    await menu('Edit it')
    fireEvent.change(box(), { target: { value: 'no' } }); await settle()
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' })); await settle(20)
    shut()
    await open()
    expect(box().value).toBe('one')
  })
})

/* ───────── the window ───────── */

const Page = feature.Page
const ENTRIES = () => [folder('beds'), file('Day 10.md'), file('Day 2.md'), file('plan.txt', { shown_as: 'text' })]
const show = async (query = '') => {
  core.reply('GET', /^\/places$/, () => ({ places: [{ id, kind: 'folder', name: 'Allotment', path: '/home/a/allotment', own: false, keep_in_step: null, obsidian: false, missing: false, created_at: 1 }], home: null }))
  core.reply('GET', /files\?/, () => ({ entries: ENTRIES(), more: 0, count: 4, mark: 'm1', same: false }))
  core.reply('GET', /files\/work/, () => [])
  core.reply('GET', /files\/content/, () => new TextFile('as it was', '"1"'))
  core.reply('GET', /files\/about/, (_, path) => ({ entry: ENTRIES().find((e) => path.includes(`path=${encodeURIComponent(e.path)}`)) ?? { name: 'pack.zip', path: 'pack.zip', kind: 'file', shown_as: 'other', size: 700, modified: 5 }, full: '/x', made: null, width: null, height: null, counted: null }))
  core.reply('GET', /deleted/, () => [])
  core.reply('GET', /sessions/, () => [])
  await look()
  await act(() => readPlaces())
  render(<MemoryRouter initialEntries={[`/files?place=${id}${query}`]}><Way /><Routes><Route path="/files/*" element={<Page />} /></Routes></MemoryRouter>)
  await settle(60)
}
let go: NavigateFunction
function Way() { go = useNavigate(); return null }
const rowsNow = () => within(screen.getByRole('tree', { name: /What is in/ })).getAllByRole('treeitem').map((r) => r.getAttribute('aria-label'))

describe('adding a place', () => {
  it('is done with Enter, and says why it was not', async () => {
    await show()
    core.reply('POST', /^\/places$/, () => new Refusal(400, 'no_folder', 'There is no folder there.'))
    fireEvent.click(screen.getByRole('button', { name: 'Add a place' })); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: /Add a folder/ })); await settle(30)
    const path = screen.getByLabelText("The folder's whole path")
    fireEvent.change(path, { target: { value: '/nowhere' } })
    // As a browser does it on Enter: through the form's own button.
    expect((path as HTMLInputElement).form!.querySelector('button[type="submit"]')).toBeTruthy()
    fireEvent.submit((path as HTMLInputElement).form!); await settle(30)
    expect(core.last('POST', /^\/places$/).body).toMatchObject({ path: '/nowhere', kind: 'folder' })
    expect(screen.getByText(/There is no folder there/)).toBeTruthy()
  })
})

describe('a folder in Files', () => {
  it('is listed as the core sorts it, and asked for in another order when a header is pressed', async () => {
    await show()
    expect(rowsNow()).toEqual(['beds', 'Day 10.md', 'Day 2.md', 'plan.txt'])
    core.reply('GET', /files\?.*down=true/, () => ({ entries: [...ENTRIES()].reverse(), more: 0, count: 4, mark: 'm2', same: false }))
    fireEvent.click(screen.getByRole('button', { name: /Sort by name/ })); await settle(30)
    expect(rowsNow()).toEqual(['plan.txt', 'Day 2.md', 'Day 10.md', 'beds'])
  })
  it('is drawn from its first part on, and whole once the rest is there', async () => {
    await show()
    core.reply('GET', /files\?/, (_, path) => { const from = Number(/from=(\d+)/.exec(path)?.[1] ?? 0); return { entries: from ? [file('z.md')] : ENTRIES(), more: from ? 0 : 1, count: 5, mark: 'm3', same: false } })
    fireEvent.keyDown(screen.getByRole('tree', { name: /What is in/ }), { key: 'F5' }); await settle(40)
    expect(rowsNow()).toEqual(['beds', 'Day 10.md', 'Day 2.md', 'plan.txt', 'z.md'])
  })
  it('opens a file with a double press, and keeps what is written until it is saved', async () => {
    await show()
    fireEvent.doubleClick(screen.getByRole('treeitem', { name: 'plan.txt' })); await settle(60)
    fireEvent.change(screen.getByLabelText('Its text'), { target: { value: 'as it is' } }); await settle(20)
    expect(kept('plan.txt')).toBe('as it is')
    core.reply('PUT', /files\/content/, () => ({ version: '"2"', size: 8, modified: 2 }))
    fireEvent.click(screen.getByRole('button', { name: 'Save' })); await settle(30)
    expect(core.last('PUT', /files\/content/).body).toBe('as it is')
    expect(kept('plan.txt')).toBeUndefined()
  })
  it('only reads a file in other letters, and says why', async () => {
    await show()
    core.reply('GET', /files\/content/, () => new TextFile(new Uint8Array([0x43, 0x61, 0x66, 0x66, 0xe8]), null, 'windows-1252'))
    fireEvent.doubleClick(screen.getByRole('treeitem', { name: 'plan.txt' })); await settle(60)
    expect(screen.getByLabelText<HTMLTextAreaElement>('Its text').value).toBe('Caffè')
    expect(screen.getByText(/only read here/).textContent).toContain('plan.txt')
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull()
  })
  it('says why a name was not given, and leaves the old one', async () => {
    await show()
    core.reply('POST', /files\/move/, () => new Refusal(409, 'there', 'There is a "plan.txt" there already.'))
    const tree = screen.getByRole('tree', { name: /What is in/ })
    fireEvent.click(screen.getByRole('treeitem', { name: 'Day 2.md' })); fireEvent.keyDown(tree, { key: 'F2' }); await settle()
    const name = screen.getByLabelText('A new name for Day 2.md')
    fireEvent.change(name, { target: { value: 'plan.txt' } }); fireEvent.keyDown(name, { key: 'Enter' }); await settle(30)
    expect(says().join(' ')).toContain('plan.txt is there already.')
    expect(rowsNow()).toContain('Day 2.md')
  })
})

describe('what another part of Demido leads to', () => {
  const shown = () => screen.queryByLabelText('Its text') !== null
  const to = async (query: string, asked: number) => { await act(async () => { await go(`/files?place=${query}`, { state: { asked } }) }); await settle(60) }
  it('is opened again when it is asked for again, though the address is the same', async () => {
    await show('&open=plan.txt')
    expect(shown()).toBe(true)
    // Beside an open file, one press opens another.
    fireEvent.click(screen.getByRole('treeitem', { name: 'Day 2.md' })); await settle(60)
    expect(screen.getByRole('treeitem', { name: 'Day 2.md' }).getAttribute('aria-current')).toBeTruthy()
    await to(`${id}&open=plan.txt`, 2)
    expect(screen.getByRole('treeitem', { name: 'plan.txt' }).getAttribute('aria-current')).toBeTruthy()
  })
  it('is given another name by its key, wherever the keyboard is in it', async () => {
    await show('&open=plan.txt')
    fireEvent.keyDown(screen.getByRole('button', { name: 'Ask Demido about this file' }), { key: 'F2' }); await settle(30)
    expect((screen.getByLabelText('A new name for plan.txt') as HTMLInputElement).value).toBe('plan.txt')
  })
  it('is never opened as text when it is none: its name alone does not say so', async () => {
    await show('&open=pack.zip')
    expect(shown()).toBe(false)
    expect(core.all('GET', /files\/content/)).toEqual([])
  })
  it('is a place too, by itself', async () => {
    await show()
    core.reply('GET', /^\/places$/, () => ({ places: [id, 'other'].map((of) => ({ id: of, kind: 'folder', name: of === id ? 'Allotment' : 'Orchard', path: `/home/a/${of}`, own: false, keep_in_step: null, obsidian: false, missing: false, created_at: 1 })), home: null }))
    await act(() => readPlaces())
    await to('other', 1)
    expect(core.last('GET', /files\?/).path).toContain('other')
    expect(screen.getByRole('tree', { name: /What is in/ }).getAttribute('aria-label')).toContain('Orchard')
  })
})

describe('a page a model gave that breaks', () => {
  it('says so in its own words, and they wait in the session’s message box', async () => {
    const core = new FakeCore()
    const versions = [{ n: 1, size: 3, made_at: 1 }]
    core.reply('GET', /artifacts\/a$/, () => ({ artifact: { id: 'a', session_id: 's', name: 'clock.html', shown_as: 'html', versions: 1, size: 3, updated_at: 1 }, versions }))
    core.reply('GET', /artifacts\/a\/versions\/1$/, () => ({ n: 1, size: 3, made_at: 1, text: '<p>12:00</p>' }))
    render(<MemoryRouter><ArtifactView session="s" id="a" folder={null} onPut={() => {}} /></MemoryRouter>); await settle(20)
    const says = (source: Window, fault: string) => act(async () => { window.dispatchEvent(new MessageEvent('message', { data: { demido: 1, fault }, source })) })
    await says(window, 'not from the page')
    expect(screen.queryByText(/does not work/)).toBeNull()
    await says(document.querySelector('iframe')!.contentWindow!, 'tick is not defined')
    expect(screen.getByText(/does not work/).textContent).toContain('“tick is not defined”')
    act(() => { fireEvent.click(screen.getByRole('button', { name: 'Ask to mend it' })) })
    expect(draftOf<{ text: string } | null>('session/s', null)?.text).toContain('Something in clock.html does not work. As it runs, it says: “tick is not defined”')
    expect(screen.queryByText(/As it runs/), 'it is said once').toBeNull()
  })
})
