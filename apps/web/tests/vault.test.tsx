/* A note: what is written in it is saved over the version it was written on, or kept until the person says what to do. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation, useNavigate, type NavigateFunction } from 'react-router'
import { look } from '@/data/core'
import { draftKey, useDrafts } from '@/data/session-files'
import { useToasts } from '@/data/toasts'
import { feature } from '@/features/vault'
import { BREAKS, FakeCore, LATER, Refusal, settle, TextFile } from './fake-core'

// The editor itself (CodeMirror) needs a browser that lays text out; what it is told and what it says is all there is here.
vi.mock('@/features/vault/editor', () => ({ default: ({ text, readOnly, onChange }: { text: string; readOnly: boolean; onChange: (t: string) => void }) => <textarea aria-label="The note" readOnly={readOnly} defaultValue={text} onChange={(e) => onChange(e.target.value)} /> }))

let core: FakeCore
let disk: Record<string, { text: string | Uint8Array; version: string | null; letters?: string }>
let go: NavigateFunction
let at = '', asks = ''
let n = 0
/** A vault of its own for each test: what is kept for one is nothing to the next. */
let vault = ''
const pathOf = (p: string) => new URLSearchParams(p.slice(p.indexOf('?'))).get('path')!

function Way() { const l = useLocation(); go = useNavigate(); at = l.pathname; asks = l.search; return null }
const Page = feature.Page
const show = async (path: string) => {
  const r = render(<MemoryRouter initialEntries={[`/vault/${vault}/${path}`]}><Way /><Routes><Route path="/vault/*" element={<Page />} /></Routes></MemoryRouter>)
  await settle(20)
  return r
}
const note = () => screen.getByLabelText<HTMLTextAreaElement>('The note')
const write = (text: string) => fireEvent.change(note(), { target: { value: text } })
const to = async (path: string) => { await act(async () => { await go(`/vault/${vault}/${path}`) }); await settle(20) }
const saves = () => core.all('PUT', /files\/content/)
const kept = (path: string) => useDrafts.getState().drafts[draftKey(`place:${vault}`, path)]
/** Longer than the pause after which a note saves itself. */
const RESTS = 950

beforeEach(async () => {
  vault = `v${++n}`
  core = new FakeCore()
  disk = { 'A.md': { text: 'first', version: '"1"' }, 'B.md': { text: 'other', version: '"b"' } }
  useToasts.setState({ toasts: [] })
  core.reply('GET', /^\/places$/, () => ({ places: [{ id: vault, kind: 'vault', name: 'Mine', path: '/v', own: true, keep_in_step: null, obsidian: false, missing: false, created_at: 1 }], home: null }))
  core.reply('GET', /\/notes$/, () => ({ notes: [], files: [], settings: { new_notes: 'root', new_notes_folder: '', attachments: '', link_format: 'shortest', markdown_links: false, update_links: true } }))
  core.reply('GET', /files\/content/, (_, p) => new TextFile(disk[pathOf(p)].text, disk[pathOf(p)].version, disk[pathOf(p)].letters))
  await look()
  const { readPlaces } = await import('@/data/places')
  await act(() => readPlaces())
})

describe('a note that could not be saved', () => {
  it('keeps what was written, and offers both when it changed on disk', async () => {
    core.reply('PUT', /files\/content/, () => new Refusal(412, 'changed', 'It changed.'))
    await show('A.md')
    write('mine')
    disk['A.md'] = { text: 'theirs', version: '"2"' }
    await settle(RESTS)
    expect(screen.getByRole('button', { name: 'Keep mine, over it' })).toBeTruthy()
    expect(note().value).toBe('mine')
    fireEvent.click(screen.getByRole('button', { name: 'Take what is on disk' })); await settle(20)
    expect(note().value).toBe('theirs')
    // And what was written can still be had back.
    await act(async () => useToasts.getState().toasts.find((t) => t.action?.label === 'Back to mine')!.action!.run()); await settle(20)
    expect(note().value).toBe('mine')
  })

  it('is kept when the note is left, said, and there when it is opened again', async () => {
    core.reply('PUT', /files\/content/, () => new Refusal(412, 'changed', 'It changed.'))
    await show('A.md')
    write('mine')
    disk['A.md'] = { text: 'theirs', version: '"2"' }
    await to('B.md')
    expect(note().value).toBe('other')
    expect(useToasts.getState().toasts.some((t) => t.text.startsWith('A was not saved.') && t.action?.label === 'Open it')).toBe(true)
    expect(kept('A.md')?.text).toBe('mine')
    await to('A.md')
    expect(note().value).toBe('mine')
    expect(screen.getByRole('button', { name: 'Take what is on disk' })).toBeTruthy()
  })

  it('is not lost when the core does not answer', async () => {
    core.reply('PUT', /files\/content/, () => BREAKS)
    await show('A.md')
    write('mine')
    await to('B.md')
    expect(kept('A.md')?.text).toBe('mine')
  })
})

describe('saving', () => {
  it('waits for the save before it, and is over the version that one made', async () => {
    core.reply('PUT', /files\/content/, () => LATER)
    await show('A.md')
    write('one'); await settle(RESTS)
    write('one two'); await settle(RESTS)
    expect(saves()).toHaveLength(1)
    await saves()[0].answer({ path: 'A.md', version: '"2"', size: 3, modified: 1 })
    expect(saves().map((s) => s.body)).toEqual(['one', 'one two'])
    expect(screen.queryByRole('button', { name: 'Keep mine, over it' })).toBeNull()
    await saves()[1].answer({ path: 'A.md', version: '"3"', size: 7, modified: 2 })
    expect(kept('A.md')).toBeUndefined()
  })
})

describe('a note that was not written as Demido writes', () => {
  it('is read in its own letters, and never written over', async () => {
    core.reply('PUT', /files\/content/, () => ({ path: 'A.md', version: '"2"', size: 3, modified: 1 }))
    disk['A.md'] = { text: new Uint8Array([0x43, 0x61, 0x66, 0x66, 0xe8]), version: null, letters: 'windows-1252' }
    await show('A.md')
    expect(note().value).toBe('Caffè')
    expect(note().readOnly).toBe(true)
    expect(screen.getByText(/only read here/).textContent).toContain('windows-1252')
    write('Caffè.'); await settle(RESTS)
    expect(saves()).toHaveLength(0)
    expect(kept('A.md')).toBeUndefined()
  })
  it('is not said to have changed when only its line ends are others', async () => {
    disk['A.md'] = { text: 'one\r\ntwo\r\n', version: '"2"' }
    useDrafts.getState().put(draftKey(`place:${vault}`, 'A.md'), { text: 'one\ntwo\n', version: '"1"', asWritten: true })
    await show('A.md')
    expect(screen.queryByRole('button', { name: 'Keep mine, over it' })).toBeNull()
    expect(kept('A.md')).toBeUndefined()
  })
})

describe('the name of a note', () => {
  const name = () => screen.getByLabelText<HTMLInputElement>("The note's name")
  const moves = () => core.all('POST', /files\/move$/)

  it('is left as it was with Escape', async () => {
    await show('A.md')
    name().focus()
    fireEvent.change(name(), { target: { value: 'Another' } })
    fireEvent.keyDown(name(), { key: 'Escape' }); await settle()
    expect(name().value).toBe('A')
    expect(moves()).toHaveLength(0)
    expect(document.activeElement).not.toBe(name())
  })

  it('is changed with Enter, with what is not saved yet', async () => {
    core.reply('PUT', /files\/content/, () => new Refusal(500, 'internal', 'The disk is full.'))
    core.reply('POST', /files\/move$/, (b) => { const { from, to: next } = b as { from: string; to: string }; disk[next] = disk[from]; return { entry: { path: next, name: next, kind: 'file' } } })
    await show('A.md')
    write('written')
    name().focus()
    fireEvent.change(name(), { target: { value: 'Another' } })
    fireEvent.keyDown(name(), { key: 'Enter' }); await settle(40)
    expect(moves()).toHaveLength(1)
    expect(at).toBe(`/vault/${vault}/Another.md`)
    expect(note().value).toBe('written')
  })
})

it('searches for what its address asks once, and not again when a note was read and left', async () => {
  core.reply('GET', /\/search/, () => [])
  await show('?q=beans')
  const box = () => screen.getByRole<HTMLInputElement>('searchbox')
  expect([box().value, asks]).toEqual(['beans', ''])
  fireEvent.change(box(), { target: { value: '' } })
  await to('A.md')
  await act(async () => { await go(-1) }); await settle(20)
  expect([box().value, asks]).toEqual(['', ''])
  await to('?q=beans')
  expect([box().value, asks]).toEqual(['beans', ''])
})
