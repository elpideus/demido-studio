/* A canvas (`.canvas`): read and written so that nothing of it is lost, and changed by hand and by keyboard; and templates for notes.
   The core is made up (tests/fake-core.ts). */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { useDrafts, type FolderEntry } from '@/data/session-files'
import { useToasts } from '@/data/toasts'
import { entryAt } from '@/features/files/kinds'
import { around, goingAlong, lineOf, readBoard, writeBoard, type Board, type Card } from '@/features/vault/board'
import NoteEditor, { formulaOf, type NoteHooks } from '@/features/vault/editor'
import Canvas, { calledOf, nextTo, partOf, pulled } from '@/features/vault/canvas'
import { dayWritten, isoWeek } from '@/features/vault/daily'
import { filled, putInto, withProperties } from '@/features/vault/templates'
import { FakeCore, LATER, Refusal, settle, TextFile } from './fake-core'

const FROM_OBSIDIAN = `{
	"nodes":[
		{"id":"g","type":"group","x":-40,"y":-40,"width":400,"height":300,"label":"Beds"},
		{"id":"a","type":"text","text":"# North\\nleeks","x":0,"y":0,"width":200,"height":100,"color":"4","ours":{"kept":[1,2]}},
		{"id":"b","type":"file","file":"notes/South.md","subpath":"#Rows","x":600,"y":0,"width":200,"height":200}
	],
	"edges":[
		{"id":"e","fromNode":"a","fromSide":"right","toNode":"b","toSide":"left","label":"then"}
	],
	"another":"program's"
}`
const card = (id: string, x: number, y: number, more: Partial<Card> = {}): Card => ({ id, type: 'text', text: id, x, y, width: 100, height: 100, ...more })

describe('a canvas file', () => {
  it('is written again letter for letter when nothing was changed', () => expect(writeBoard(readBoard(FROM_OBSIDIAN))).toBe(FROM_OBSIDIAN))
  it('keeps a line that was given no name of its own', () => expect(readBoard('{"nodes":[],"edges":[{"fromNode":"a","toNode":"b"}]}').edges).toMatchObject([{ fromNode: 'a', toNode: 'b' }]))
  it('may be empty', () => expect(readBoard(' ')).toEqual({ nodes: [], edges: [], rest: {} }))
  it('is not opened when it is something else, or has a card that would be lost', () => {
    expect(() => readBoard('not json')).toThrow()
    expect(() => readBoard('[1]')).toThrow()
    expect(() => readBoard('{"nodes":[{"id":"a","type":"hologram","x":0,"y":0,"width":1,"height":1}]}')).toThrow()
    expect(() => readBoard('{"nodes":[{"id":"a","type":"text","x":0,"y":0,"width":1,"height":1},{"id":"a","type":"text","x":0,"y":0,"width":1,"height":1}]}')).toThrow()
  })
})
describe('where things are on a board', () => {
  it('a group takes along what lies in it', () => {
    const all = [card('g', 0, 0, { type: 'group', width: 400, height: 400 }), card('in', 50, 50), card('half', 350, 50)]
    expect([...goingAlong(all, new Set(['g']))]).toEqual(['g', 'in'])
    expect(around(all)).toEqual({ x: 0, y: 0, width: 450, height: 400 })
  })
  it('a line whose card is not there is not drawn', () => {
    const cards = new Map([['a', card('a', 0, 0)]])
    expect(lineOf({ id: 'e', fromNode: 'a', toNode: 'gone' }, cards)).toBeNull()
  })
  it('an edge that is pulled stops before the card is gone', () => {
    expect(pulled(card('a', 0, 0), 'w', 500, 0)).toMatchObject({ x: 20, width: 80 })
    expect(pulled(card('a', 0, 0), 'se', 40, 40)).toMatchObject({ x: 0, y: 0, width: 140, height: 140 })
  })
  it('the arrows go to the nearest card that way', () => {
    const all = [card('a', 0, 0), card('right', 300, 0), card('far', 900, 0), card('under', 0, 400)]
    expect(nextTo(all, all[0]!, 'right')!.id).toBe('right')
    expect(nextTo(all, all[0]!, 'down')!.id).toBe('under')
    expect(nextTo(all, all[0]!, 'left')).toBeNull()
  })
  it('a card is called by its first words', () => expect(calledOf(card('a', 0, 0, { text: '\n## The **north** bed\nmore' }))).toBe('The north bed'))
  it('a part of a note is what stands under its heading', () => expect(partOf('# A\none\n## B\ntwo\n# C\nthree', '#A')).toBe('# A\none\n## B\ntwo'))
})

/* ───────── changed in the window ───────── */

let core: FakeCore
let n = 0
class Seen { observe() {} disconnect() {} unobserve() {} }
const where = () => `place:c${n}`
/** What was saved. (The made-up core reads JSON that it is sent.) */
const saved = (): Board => readBoard(JSON.stringify(core.last('PUT', /content/).body))
const open = async (text = FROM_OBSIDIAN) => {
  core.reply('GET', /content/, (_, path) => (path.includes('South') ? new TextFile('# South\n\n# Rows\nbeans', '"n"') : new TextFile(text, '"1"')))
  core.reply('POST', /there/, (b) => (b as { paths: string[] }).paths.filter((p) => p === 'notes/South.md').map((p): FolderEntry => ({ ...entryAt(p), size: 9, modified: 1 })))
  core.reply('PUT', /content/, () => ({ version: `"v${core.all('PUT', /content/).length}"`, size: 1, modified: 2 }))
  const opened = vi.fn()
  render(<MemoryRouter><Canvas where={where()} entry={entryAt('boards/Plan.canvas')} onOpen={opened} frame={(p) => <>{p.state}{p.notice}{p.body}</>} /></MemoryRouter>)
  await settle(60)
  return opened
}
const board = () => screen.getByRole('application')
const key = (k: string, more = {}) => fireEvent.keyDown(board(), { key: k, ...more })

beforeEach(() => {
  n++
  core = new FakeCore()
  vi.stubGlobal('ResizeObserver', Seen)
  // Nothing is laid out here: the board is as large as a window's.
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(1200)
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(800)
  useToasts.setState({ toasts: [] })
  useDrafts.setState({ drafts: {} })
})

describe('a board', () => {
  it('shows its cards, also a part of a note named from the top of the vault', async () => {
    const opened = await open()
    expect(screen.getByText('leeks')).toBeTruthy()
    expect(screen.getByText('beans')).toBeTruthy()
    fireEvent.doubleClick(screen.getByText('beans'))
    expect(opened).toHaveBeenCalledWith(expect.objectContaining({ path: 'notes/South.md' }), expect.objectContaining({ anchor: 'Rows' }))
  })
  it('is changed by keyboard, saved a moment after, and undone', async () => {
    await open()
    key('End'); key('ArrowLeft')
    key('ArrowRight', { ctrlKey: true }); key('ArrowDown', { ctrlKey: true }); await settle(1000)
    expect(core.last('PUT', /content/).headers.get('if-match')).toBe('"1"')
    expect(saved().nodes.find((c) => c.id === 'a')).toMatchObject({ x: 20, y: 20, ours: { kept: [1, 2] } })
    key('z', { ctrlKey: true }); key('z', { ctrlKey: true }); await settle(1000)
    expect(saved()).toEqual(readBoard(FROM_OBSIDIAN))
    key('y', { ctrlKey: true }); await settle(1000)
    expect(saved().nodes.find((c) => c.id === 'a')).toMatchObject({ x: 20, y: 0 })
  })
  it('gets a new card, which is gone again when nothing is written on it', async () => {
    await open()
    key('n'); await settle(10)
    fireEvent.change(screen.getByLabelText('What is written on the card'), { target: { value: 'onions' } })
    fireEvent.keyDown(screen.getByLabelText('What is written on the card'), { key: 'Escape' }); await settle(1000)
    expect(saved().nodes.at(-1)).toMatchObject({ type: 'text', text: 'onions' })
    key('n'); await settle(10)
    fireEvent.keyDown(screen.getByLabelText('What is written on the card'), { key: 'Escape' }); await settle(1000)
    expect(saved().nodes).toHaveLength(4)
    // The card and what was written on it are one step; the one that stayed empty is none.
    key('z', { ctrlKey: true }); await settle(1000)
    expect(saved()).toEqual(readBoard(FROM_OBSIDIAN))
    key('y', { ctrlKey: true }); await settle(1000)
    expect(saved().nodes.at(-1)).toMatchObject({ type: 'text', text: 'onions' })
  })
  it('keeps what was changed on it while files were on their way to it', async () => {
    await open()
    core.reply('POST', /there/, () => LATER)
    vi.stubGlobal('XMLHttpRequest', class { status = 200; responseText = '{"entry":null,"undo":null}'; upload = {}; onload = () => {}; open() {} setRequestHeader() {} send() { this.onload() } })
    act(() => { fireEvent.paste(board(), { clipboardData: { getData: () => '', files: [new File(['x'], 'new.png')], items: [] } }) }); await settle(30)
    await core.last('POST', /there/).answer([]); await settle(60)
    // While it is asked where they are now, a card is moved.
    key('End'); key('ArrowRight', { ctrlKey: true })
    await core.last('POST', /there/).answer([{ ...entryAt('boards/new.png'), shown_as: 'image' }]); await settle(1000)
    expect(saved().nodes.find((c) => c.id === 'b')).toMatchObject({ x: 620 })
    expect(saved().nodes.at(-1)).toMatchObject({ type: 'file', file: 'boards/new.png' })
  })
  it('keeps the words of a card that is being written when the page goes', async () => {
    await open()
    key('n'); await settle(10)
    fireEvent.change(screen.getByLabelText('What is written on the card'), { target: { value: 'onions' } })
    act(() => { window.dispatchEvent(new Event('pagehide')) })
    expect(Object.values(useDrafts.getState().drafts)[0]?.text).toContain('onions')
  })
  it('loses the lines of a card that is deleted, and no others', async () => {
    await open()
    key('End'); key('Delete'); await settle(1000)
    expect(saved()).toMatchObject({ nodes: [{ id: 'g' }, { id: 'a' }], edges: [], rest: { another: "program's" } })
  })
  it('that something else changed is not written over', async () => {
    await open()
    core.reply('PUT', /content/, () => new Refusal(412, 'changed', 'It changed.'))
    key('End'); key('Delete'); await settle(1000)
    expect(screen.getByText(/changed on disk while/)).toBeTruthy()
    core.reply('PUT', /content/, () => ({ version: '"9"', size: 1, modified: 2 }))
    fireEvent.click(screen.getByRole('button', { name: /Keep mine/ })); await settle(30)
    expect(core.last('PUT', /content/).headers.get('if-match')).toBe('*')
  })
  it('that cannot be read is left alone', async () => {
    await open('{"nodes": 3}')
    expect(screen.getByText(/could not be opened/)).toBeTruthy()
    await settle(1000)
    expect(core.all('PUT', /content/)).toEqual([])
  })
  it('takes cards that were copied from another', async () => {
    await open()
    act(() => { fireEvent.paste(board(), { clipboardData: { getData: () => '{"nodes":[{"id":"a","type":"text","text":"again","x":0,"y":0,"width":100,"height":60}],"edges":[]}', files: [] } }) }); await settle(1000)
    const made = saved().nodes.at(-1)!
    expect(made).toMatchObject({ text: 'again' })
    expect(made.id).not.toBe('a')
  })
})

/* ───────── formulas in a note ───────── */

describe('a link of the web in a note', () => {
  const hooks = (follow: NoteHooks['follow'] = () => {}): NoteHooks => ({ resolve: (t) => (t === 'My Note.md' ? t : null), urlOf: (p) => p, textOf: async () => '', follow, tag: () => {}, notes: () => [] })
  const drawn = (text: string, follow?: NoteHooks['follow']) => render(<NoteEditor text={text} readOnly={false} source={false} hooks={hooks(follow)} onChange={() => {}} onSave={() => {}} />).container
  it('may have a "%" of its own, and the note is drawn all the same', () => {
    const box = drawn('See [the offer](100%.md) and [mine](My%20Note.md), **now**.')
    expect([...box.querySelectorAll('.cm-wikilink')].map((a) => [a.textContent, a.classList.contains('cm-wikilink--missing')])).toEqual([['the offer', true], ['mine', false]])
  })
  it('leads to the same note out of a table', () => {
    const follow = vi.fn(), box = drawn('| a |\n|---|\n| [mine](My%20Note.md) |\n\nend', follow)
    fireEvent.mouseDown(box.querySelector('.cm-table .cm-mdlink')!)
    expect(follow).toHaveBeenCalledWith('My Note.md', '', false)
  })
})

describe('a picture in a note, written in Markdown’s own way', () => {
  const hooks: NoteHooks = { resolve: (t) => (['pics/x.png', 'My plan.pdf', 'My sea.jpg'].includes(t) ? t : null), urlOf: (p) => `/file/${p}`, textOf: async () => '', follow: () => {}, tag: () => {}, notes: () => [] }
  const drawn = (text: string) => render(<NoteEditor text={text} readOnly={false} source={false} hooks={hooks} onChange={() => {}} onSave={() => {}} />).container
  it('is drawn, as wide as it says', () => {
    const box = drawn('First.\n\n![A house x2](pics/x.png) and ![sea|200x90](My%20sea.jpg "By me") and ![](<My sea.jpg>)')
    expect([...box.querySelectorAll<HTMLImageElement>('img.cm-embed-picture')].map((i) => [i.getAttribute('src'), i.alt, i.style.width])).toEqual([['/file/pics/x.png', 'A house x2', ''], ['/file/My sea.jpg', 'sea', '200px'], ['/file/My sea.jpg', 'My sea.jpg', '']])
  })
  it('is not fetched from elsewhere, and leads there; what is no picture, or not there, is a link', () => {
    const box = drawn('First.\n\n![A cat](https://pics.example/cat.png), ![plan](My%20plan.pdf), ![gone](gone.png)')
    expect(box.querySelectorAll('img.cm-embed-picture')).toHaveLength(0)
    expect([...box.querySelectorAll('.cm-mdlink--out')].map((a) => [a.textContent, a.getAttribute('title')])).toEqual([['A cat', 'https://pics.example/cat.png']])
    expect([...box.querySelectorAll('.cm-wikilink')].map((a) => [a.textContent, a.classList.contains('cm-wikilink--missing')])).toEqual([['plan', false], ['gone', true]])
  })
})

describe('a formula in a note', () => {
  it('is what reads as one, and money is not', () => {
    expect(formulaOf('$a^2+b^2$')).toEqual({ tex: 'a^2+b^2', apart: false })
    expect(formulaOf('$$\n\\frac{1}{3}\n$$')).toEqual({ tex: '\\frac{1}{3}', apart: true })
    expect(formulaOf('$5 and it costs $')).toBeNull()
    expect(formulaOf('$x^2$ and $y^2$')).toBeNull()
  })
})

/* ───────── templates ───────── */

const DAY = new Date(2027, 0, 3, 7, 5, 9), SET = { folder: 'Templates', date: 'YYYY-MM-DD', time: 'HH:mm' }
describe('a template', () => {
  it('is filled in, also in a form of its own', () => expect(filled('{{title}} {{date}} {{time}} {{date:dddd Do MMMM}} {{other}}', 'Beds', SET, DAY)).toBe('Beds 2027-01-03 07:05 Sunday 3rd January {{other}}'))
  it('gives a note the properties it lacks, and changes none', () => {
    expect(withProperties('status: open\ntags: [a]\nempty:', 'status: new\ntags: [a, b]\nempty: 1\nmore: yes')).toBe('status: open\ntags: [a, b]\nempty: 1\nmore: yes')
    expect(withProperties('zip: 00184\nphone: +39055\nids: [007]', 'code: 007\nids: [008]')).toBe('zip: 00184\nphone: +39055\nids: [007, 008]\ncode: 007')
    expect(withProperties(null, 'a: 1')).toBe('a: 1')
    expect(withProperties('a: [', 'b: 1')).toBe('a: [')
  })
  it('puts its words where the cursor is, not its properties', () => expect(putInto('text', '---\na: 1\n---\nwords', 'T', SET, DAY)).toEqual({ front: 'a: 1', words: 'words' }))
})
describe("a day in Moment's letters", () => {
  it('knows the week it is in, by both ways of counting', () => {
    expect(isoWeek(DAY)).toEqual({ week: 53, year: 2026 })
    expect(dayWritten('GGGG-[W]WW gggg-ww', DAY)).toBe('2026-W53 2027-02')
    expect(dayWritten('h:mm:ss A [at] H DDDD', DAY)).toBe('7:05:09 AM at 7 003')
  })
})
