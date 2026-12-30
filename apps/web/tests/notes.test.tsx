/* The Vault around a note: the notes by their folders, what a note holds, the day's note, going to a note by its name, tags,
   stars, and a note that is moved while it is open. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router'
import { look } from '@/data/core'
import { readPlaces, type NoteSummary, type Place } from '@/data/places'
import { bring } from '@/features/files/ops'
import { bump } from '@/features/files/undo'
import { feature } from '@/features/vault'
import { dayWritten, todaysNote } from '@/features/vault/daily'
import { headingsOf, lineStart, resolver, wordsIn } from '@/features/vault/links'
import { Properties, turned } from '@/features/vault/properties'
import { answers, offers } from '@/features/vault/switcher'
import { near, notesTree, tagTree, wordsSought } from '@/features/vault/tree'
import { FakeCore, Refusal, settle, TextFile } from './fake-core'

vi.mock('@/features/vault/editor', () => ({ default: ({ text, onChange }: { text: string; onChange: (t: string) => void }) => <textarea aria-label="The note" defaultValue={text} onChange={(e) => onChange(e.target.value)} /> }))
vi.mock('@/features/vault/graph', () => ({ default: () => <p>The graph</p> }))

const note = (path: string, more: Partial<NoteSummary> = {}): NoteSummary => ({ path, title: path.split('/').at(-1)!.replace(/\.md$/, ''), tags: [], aliases: [], links_in: 0, links_out: 0, words: 3, size: 20, modified: 1, ...more }) as NoteSummary
const NAME = { by: 'name', down: false } as const

describe('the tree of the notes', () => {
  const notes = [note('Leeks.md'), note('Garden/Beds/North.md'), note('Garden/Squash.md'), note('Day 10.md'), note('Day 2.md')]
  it('has folders first, and what is in the open ones', () => {
    expect(notesTree(notes, [], [], new Set(), NAME).map((r) => [r.name, r.depth])).toEqual([['Garden', 0], ['Day 2', 0], ['Day 10', 0], ['Leeks', 0]])
    expect(notesTree(notes, [], [], new Set(['Garden', 'Garden/Beds']), NAME).map((r) => [r.name, r.depth])).toEqual([['Garden', 0], ['Beds', 1], ['North', 2], ['Squash', 1], ['Day 2', 0], ['Day 10', 0], ['Leeks', 0]])
  })
  it('shows an empty folder that was just made, and other files when they are asked for', () => {
    expect(notesTree(notes, ['pond.png'], ['Sky'], new Set(), NAME).map((r) => r.name)).toEqual(['Garden', 'Sky', 'Day 2', 'Day 10', 'Leeks', 'pond.png'])
  })
})

describe('the tree of the tags', () => {
  const tags = ['row/10', 'row/2', 'garden', 'garden/beds'].map((tag) => ({ tag, notes: 1 })), notes = [{ tags: ['row/10', 'row/2'] }, { tags: ['row/2', 'garden'] }, { tags: ['garden/beds'] }]
  it('has a line for a tag that is only the beginning of others, and counts what is under it once a note', () => {
    expect(tagTree(tags, notes, new Set()).map((r) => [r.tag, r.depth, r.notes])).toEqual([['garden', 0, 2], ['garden/beds', 1, 1], ['row', 0, 2], ['row/2', 1, 1], ['row/10', 1, 1]])
  })
  it('hides what is under one that is shut', () => {
    expect(tagTree(tags, notes, new Set(['row'])).map((r) => r.tag)).toEqual(['garden', 'garden/beds', 'row'])
  })
})

describe('what a note holds', () => {
  it('has its headings with their lines, and none out of a block of code', () => {
    const text = '---\ntags: [a]\n# not one\n---\n# Leeks\n\n```sh\n# a remark\n```\n## Sow **early** ##\ntext\n'
    expect(headingsOf(text)).toEqual([{ level: 1, text: 'Leeks', line: 5 }, { level: 2, text: 'Sow early', line: 10 }])
    expect(text.slice(lineStart(text, 10)).startsWith('## Sow')).toBe(true)
  })
  it('counts words, in writing without spaces too', () => {
    expect(wordsIn('One, two  -- three.')).toBe(3)
    expect(wordsIn('畑の水')).toBe(3)
    expect(wordsIn('')).toBe(0)
  })
})

describe('where a link leads', () => {
  it('is the note of that name, also when the name came from a Mac, which writes an accent apart', () => {
    const find = resolver(['Home.md', 'Posti/Caffe\u0300.md'])
    expect([find('Caff\u00e8', 'Home.md'), find('posti/caff\u00e8', 'Home.md')]).toEqual(['Posti/Caffe\u0300.md', 'Posti/Caffe\u0300.md'])
  })
})

describe('the day in the name of a note', () => {
  const day = new Date(2026, 2, 7, 9, 5)
  it('is written as Obsidian writes it', () => {
    expect(dayWritten('YYYY-MM-DD', day)).toBe('2026-03-07')
    expect(dayWritten('dddd D MMMM YY, HH:mm [Day]', day)).toBe('Saturday 7 March 26, 09:05 Day')
    expect(dayWritten('YYYY/MM-MMMM/YYYY-MM-DD', day)).toBe('2026/03-March/2026-03-07')
  })
  it('puts the note where the settings say, else beside the last of its kind', async () => {
    const core = new FakeCore(), place = { id: 'd' } as Place
    core.reply('GET', /files\/content/, () => new TextFile('{"folder":"/Days/","format":"D MMM","template":"Forms/Day"}', '1'))
    expect(await todaysNote(place, [], day)).toEqual({ path: 'Days/7 Mar.md', template: 'Forms/Day.md' })
    core.reply('GET', /files\/content/, () => new TextFile('not json', '1'))
    expect(await todaysNote(place, [note('Log/2026-03-06.md'), note('Leeks.md')], day)).toEqual({ path: 'Log/2026-03-07.md', template: null })
    expect((await todaysNote(place, [], day)).path).toBe('2026-03-07.md')
  })
})

describe('going to a note by its name', () => {
  const notes = [note('Compost.md', { modified: 1 }), note('Journal/Compost journal 1.md', { modified: 9 }), note('Garden/Soil.md', { aliases: ['Compost heap'], modified: 5 })]
  it('puts the best answer first', () => {
    expect(offers(notes, [], 'compost').map((o) => [o.title, o.by])).toEqual([['Compost', undefined], ['Soil', 'Compost heap'], ['Compost journal 1', undefined]])
    expect(offers(notes, [], 'cj1').map((o) => o.title)).toEqual(['Compost journal 1'])
    expect(offers(notes, [], 'journal/co').map((o) => o.title)).toEqual(['Compost journal 1'])
    expect(answers('Leeks', 'xyz')).toBeNull()
  })
  it('has the notes opened last first while nothing is typed, and never the one that is open', () => {
    expect(offers(notes, ['Compost.md', 'gone.md', 'Garden/Soil.md'], '', 'Compost.md').map((o) => o.title)).toEqual(['Soil', 'Compost journal 1'])
  })
})

describe('what was searched for', () => {
  it('is marked by its words, not by where it was looked for', () => {
    expect(wordsSought('"late frost" beans tag:garden -path:old')).toEqual(['late frost', 'beans'])
  })
  it('is in view in a long line', () => {
    const line = near(`${'word '.repeat(60)}frost ${'word '.repeat(60)}`, ['frost'])
    expect(line).toContain('frost')
    expect(line.indexOf('frost')).toBeLessThan(60)
  })
})

describe('another kind for a property', () => {
  const now = new Date(2026, 2, 7, 9, 5)
  it('keeps what can be kept', () => {
    expect(turned('12 beds', 'number', now)).toBe(12)
    expect(turned('a, b', 'list', now)).toEqual(['a', 'b'])
    expect(turned(['a', 'b'], 'text', now)).toBe('a, b')
    expect(turned('yes', 'checkbox', now)).toBe(true)
    expect(turned('soon', 'date', now)).toBe('2026-03-07')
    expect(turned('2026-01-02', 'datetime', now)).toBe('2026-01-02T09:05:00')
  })
})

describe('a property that is changed', () => {
  const changed = (front: string, how: () => void) => {
    const told = vi.fn<(front: string) => void>()
    render(<Properties front={front} readOnly={false} onChange={told} onFollow={() => {}} />)
    how()
    return told.mock.lastCall?.[0]
  }
  const FRONT = 'phone: +39055123456 # home\nzip: 00184\ncard: 1234567890123456789\ncolour: 0xFF\n# what is left to do\ndone: false # soon\ntags:\n- a\n- b\nabout: a line that is a good deal longer than the eighty letters after which a line would be folded in two'
  it('is the only one that is written anew', () => {
    expect(changed(FRONT, () => fireEvent.click(screen.getByRole('checkbox')))).toBe(FRONT.replace('done: false', 'done: true'))
  })
  it('is shown as it is written when it is more than a number', () => {
    render(<Properties front={FRONT} readOnly={false} onChange={() => {}} onFollow={() => {}} />)
    expect(['phone', 'zip', 'card'].map((of) => screen.getByLabelText<HTMLInputElement>(of).value)).toEqual(['+39055123456', '00184', '1234567890123456789'])
  })
  it('keeps the remarks and the line ends around it', () => {
    expect(changed('a: 1\r\nb: 2\r\n# of c\r\nc: 3', () => { fireEvent.change(screen.getByLabelText('b'), { target: { value: '5' } }) })).toBe('a: 1\r\nb: 5\r\n# of c\r\nc: 3')
  })
  it('stays a list in its line', () => {
    expect(changed('tags: [a, b]\nn: 007', () => { const add = screen.getByLabelText('Add one to tags'); fireEvent.change(add, { target: { value: 'c' } }); fireEvent.keyDown(add, { key: 'Enter' }) })).toBe('tags: [a, b, c]\nn: 007')
  })
  it('is none where no list of properties stands', () => {
    render(<Properties front="- a" readOnly={false} onChange={() => {}} onFollow={() => {}} />)
    expect(screen.queryByRole('button', { name: 'Add a property' })).toBeNull()
  })
})

/* ───────── the window ───────── */

let core: FakeCore
let notes: NoteSummary[]
let vault = '', at = '', n = 0
const Page = feature.Page
function Way() { const l = useLocation(); at = decodeURIComponent(l.pathname) + l.search; return null }
const show = async (path = '') => {
  render(<MemoryRouter initialEntries={[`/vault/${vault}/${path}`]}><Way /><Routes><Route path="/vault/*" element={<Page />} /></Routes></MemoryRouter>)
  await settle(60)
}
const rows = () => within(screen.getByRole('tree', { name: 'Notes' })).getAllByRole('treeitem').map((r) => r.getAttribute('aria-label'))

beforeEach(async () => {
  vault = `n${++n}`
  notes = [note('Leeks.md', { tags: ['garden/beds'] }), note('Garden/Squash.md', { tags: ['garden'], modified: 5 }), note('Garden/Beans.md')]
  core = new FakeCore()
  core.reply('GET', /^\/places$/, () => ({ places: [{ id: vault, kind: 'vault', name: 'Mine', path: '/v', own: true, keep_in_step: null, obsidian: false, missing: false, created_at: 1 }], home: null }))
  core.reply('GET', /\/notes$/, () => ({ notes, files: [], settings: { new_notes: 'root', new_notes_folder: '', attachments: '', link_format: 'shortest', markdown_links: false, update_links: true } }))
  core.reply('GET', /files\/content/, () => new TextFile('# As it was', '"1"'))
  await look()
  await act(() => readPlaces())
})

describe('the Vault', () => {
  it('opens on what was changed lately, and opens a note from its tree', async () => {
    await show()
    expect(screen.getByRole('heading', { name: 'Changed lately' })).toBeTruthy()
    expect(rows()).toEqual(['Garden', 'Leeks'])
    fireEvent.click(screen.getByRole('treeitem', { name: 'Garden' })); await settle(20)
    expect(rows()).toEqual(['Garden', 'Beans', 'Squash', 'Leeks'])
    fireEvent.click(screen.getByRole('treeitem', { name: 'Squash' })); await settle(40)
    expect(at).toBe(`/vault/${vault}/Garden/Squash.md`)
    expect(screen.getByLabelText<HTMLInputElement>("The note's name").value).toBe('Squash')
  })

  it('shows the way to a note that was opened from elsewhere', async () => {
    await show('Garden/Beans.md')
    expect(rows()).toEqual(['Garden', 'Beans', 'Squash', 'Leeks'])
    expect(screen.getByRole('treeitem', { name: 'Beans' }).getAttribute('aria-current')).toBe('true')
  })

  it('keeps a star with its note when it is moved, and the note stays open', async () => {
    await show('Leeks.md')
    fireEvent.click(screen.getByRole('button', { name: 'Star' })); await settle(20)
    expect(screen.getAllByRole('button', { name: /^Leeks/ }).length).toBeGreaterThan(0)
    core.reply('GET', /files\?/, () => ({ entries: [], more: 0 }))
    core.reply('POST', /files\/bring/, () => { notes = notes.map((x) => (x.path === 'Leeks.md' ? { ...x, path: 'Garden/Leeks.md' } : x)); return { entries: [{ place: vault, entry: { name: 'Leeks.md', path: 'Garden/Leeks.md', kind: 'file', shown_as: 'markdown', size: 20, modified: 2 } }], moves: [{ from: { place: vault, path: 'Leeks.md' }, to: { place: vault, path: 'Garden/Leeks.md' } }], there: [], there_more: 0, skipped: 0, failed: [], stopped: false, undo: 'u1', links_updated: 0, links_left: 0, links_failed: [] } })
    await act(() => bring([{ where: `place:${vault}`, path: 'Leeks.md', name: 'Leeks.md', kind: 'file', shown_as: 'markdown' }], `place:${vault}`, 'Garden', false, 'Garden')); await settle(400)
    expect(at).toBe(`/vault/${vault}/Garden/Leeks.md`)
    expect(screen.getByRole('button', { name: 'Star' }).getAttribute('aria-pressed')).toBe('true')
  })

  it('has canvases among its notes, and opens one itself', async () => {
    core.reply('GET', /\/notes$/, () => ({ notes, files: ['Garden/hill.png', 'Garden/Plan.canvas'], settings: { new_notes: 'root', new_notes_folder: '', attachments: '', link_format: 'shortest', markdown_links: false, update_links: true } }))
    core.reply('GET', /files\/content/, () => new TextFile('{"nodes":[{"id":"a","type":"text","text":"onions","x":0,"y":0,"width":100,"height":100}],"edges":[]}', '"1"'))
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} unobserve() {} })
    await show('Garden/Plan.canvas'); await settle(300)
    expect(rows()).toEqual(['Garden', 'Beans', 'Plan.canvas', 'Squash', 'Leeks'])
    expect(await screen.findByRole('application')).toBeTruthy()
    expect(at).toBe(`/vault/${vault}/Garden/Plan.canvas`)
  })

  it('begins a note with a template, under the name that is given', async () => {
    notes = [...notes, note('Forms/Week.md')]
    const asked: [string, unknown][] = []
    core.reply('GET', /templates\.json/, () => new TextFile('{"folder":"Forms","dateFormat":"[on] YYYY"}', '"t"'))
    core.reply('GET', /content\?path=Forms/, () => new TextFile('# {{title}} {{date}}', '"w"'))
    core.reply('POST', /\/files$/, (b) => { asked.push(['made', (b as { path: string }).path]); return { name: 'Third.md', path: 'Third.md', kind: 'file', shown_as: 'markdown', size: 0, modified: 2, undo: 'u' } })
    core.reply('PUT', /files\/content/, (b) => { asked.push(['written', b]); return { version: '"2"', size: 1, modified: 2 } })
    await show()
    fireEvent.click(screen.getByRole('button', { name: 'More for Notes' })); await settle(30)
    fireEvent.click(screen.getByRole('menuitem', { name: /New note from a template/ })); await settle(40)
    expect(screen.getAllByRole('option').map((o) => o.textContent)).toEqual(['Week'])
    fireEvent.click(screen.getByRole('option', { name: 'Week' })); await settle(30)
    fireEvent.change(screen.getByLabelText('Its name'), { target: { value: 'Third' } })
    fireEvent.click(screen.getByRole('button', { name: 'Make it' })); await settle(60)
    expect(asked).toEqual([['made', 'Third.md'], ['written', `# Third on ${new Date().getFullYear()}`]])
    expect(at).toBe(`/vault/${vault}/Third.md`)
  })

  it('searches for a tag that is pressed, and opens a found note at its line', async () => {
    core.reply('GET', /tags/, () => [{ tag: 'garden', notes: 2 }, { tag: 'garden/beds', notes: 1 }])
    core.reply('GET', /search/, () => [{ path: 'Garden/Squash.md', title: 'Squash', lines: [{ line: 3, text: 'about #garden' }] }])
    await show()
    fireEvent.click(screen.getByRole('button', { name: /^Tags/ })); await settle(40)
    fireEvent.click(screen.getAllByRole('treeitem', { name: /^#?garden/ })[0]!); await settle(300)
    expect(screen.getByLabelText<HTMLInputElement>('Search the notes').value).toBe('tag:garden')
    fireEvent.click(screen.getByRole('treeitem', { name: 'Squash' })); await settle(40)
    expect(at).toContain(`/vault/${vault}/Garden/Squash.md`)
  })

  it('says that an open note was taken away outside, and puts it back with what it says', async () => {
    let there = true
    core.reply('GET', /files\/content/, () => (there ? new TextFile('# As it was', '"1"') : new Refusal(404, 'not_found', 'There is no file "Leeks.md".')))
    core.reply('POST', /files$/, () => { there = true; return { path: 'Leeks.md', name: 'Leeks.md', kind: 'file', size: 0 } })
    core.reply('PUT', /files\/content/, () => ({ path: 'Leeks.md', size: 11, modified: 1, version: '"2"' }))
    await show('Leeks.md')
    // Taken away for a moment only, as some programs save a file: nothing is said.
    there = false; act(() => bump(`place:${vault}`)); await settle(200)
    there = true; await settle(1300)
    expect(screen.queryByText(/not there any more/)).toBeNull()
    there = false; act(() => bump(`place:${vault}`)); await settle(1400)
    expect(screen.getByText(/not there any more/)).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Put it back' })); await settle(60)
    expect(core.last('PUT', /files\/content/).body).toBe('# As it was')
    expect(core.last('PUT', /files\/content/).headers.get('if-match')).toBe('*')
    expect(screen.queryByText(/not there any more/)).toBeNull()
  })

  it('goes back to where the person was', async () => {
    await show('Leeks.md')
    fireEvent.click(screen.getByRole('treeitem', { name: 'Garden' })); await settle(20)
    fireEvent.click(screen.getByRole('treeitem', { name: 'Beans' })); await settle(40)
    fireEvent.keyDown(document.body, { key: 'ArrowLeft', altKey: true }); await settle(40)
    expect(at).toBe(`/vault/${vault}/Leeks.md`)
    fireEvent.keyDown(document.body, { key: 'ArrowRight', altKey: true }); await settle(40)
    expect(at).toBe(`/vault/${vault}/Garden/Beans.md`)
  })
})
