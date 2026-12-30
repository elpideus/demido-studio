/* The Email screen: several mailboxes as one, messages chosen together, where a search looks, and what a message shows. */
import { useState } from 'react'
import { beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, useLocation, useNavigate, type NavigateFunction } from 'react-router'
import { draftNames, dropDraft } from '@/data/drafts'
import { useLocal } from '@/data/local-models'
import { useProviders } from '@/data/providers'
import { useToasts } from '@/data/toasts'
import { Email } from '@/features/email'
import { To } from '@/features/email/to'
import { calledIn, inRows, linked, people, pieces, titleOf, voices, type Summary } from '@/features/email/words'
import { FakeCore, Refusal, settle } from './fake-core'

let core: FakeCore
const account = (id: string, label: string) => ({ id, address: `${id}@example.com`, label, preset: 'other', incoming: 'imap', has_labels: false, imap_host: 'h', imap_port: 1, smtp_host: 'h', smtp_port: 1, username: id, password: null })
const mail = (of: string, uid: number, more: Partial<Summary> = {}): Summary => ({ account: of, folder: 'INBOX', uid, from: `Person ${uid} <p${uid}@example.com>`, to: `${of}@example.com`, cc: '', subject: `Subject ${uid}`, date: uid * 1000, seen: true, size: 1, flagged: false, validity: 7, ...more })
const folders = (of: string) => [{ name: 'INBOX', role: 'inbox', unseen: mails.filter((m) => m.account === of && m.folder === 'INBOX' && !m.seen).length, total: 9 }, { name: 'Put away', role: 'archive', unseen: 0, total: 0 }, { name: 'Bin', role: 'trash', unseen: 0, total: 2 }, { name: 'Garden', role: null, unseen: 3, total: 4, delim: '/' }]
let mails: Summary[] = []
const idOf = (path: string) => /^\/email\/accounts\/([^/]+)/.exec(path)![1]!
const folderOf = (path: string) => decodeURIComponent(/folder=([^&]+)/.exec(path)![1]!)
const show = async (at = '/email') => { const r = render(<MemoryRouter initialEntries={[at]}><Email /></MemoryRouter>); await settle(10); return r }
const press = async (name: string | RegExp, how: MouseEventInit = {}) => { fireEvent.click(screen.getAllByRole('button', { name })[0]!, how); await settle(5) }
const listed = () => [...document.querySelectorAll('[data-id] .d-row__sub')].map((e) => e.textContent)
const chosen = () => document.querySelectorAll('.d-item[data-chosen]').length

beforeEach(() => {
  core = new FakeCore()
  localStorage.clear()
  for (const name of draftNames('')) dropDraft(name)
  useToasts.setState({ toasts: [] })
  mails = [mail('home', 1), mail('home', 3, { seen: false }), mail('work', 2), mail('work', 4)]
  core.reply('GET', /^\/(local-)?models|^\/providers/, () => [])
  core.reply('GET', /^\/settings/, () => ({}))
  core.reply('GET', /^\/email\/accounts$/, () => [account('home', 'Home'), account('work', 'Work')])
  core.reply('GET', /folders(\?fresh=true)?$/, (_, p) => folders(idOf(p)))
  core.reply('GET', /\/snoozed$|^\/email\/outbox$/, () => [])
  core.reply('GET', /drafts$/, () => [])
  core.reply('GET', /\/messages\?/, (_, p) => mails.filter((m) => m.account === idOf(p) && m.folder === folderOf(p)).sort((a, b) => b.date! - a.date!))
  core.reply('GET', /\/messages\/\d+\?/, (_, p) => ({ ...mails.find((m) => m.account === idOf(p) && m.uid === Number(/messages\/(\d+)/.exec(p)![1]))!, text: 'Hello.\n\n> one\n> two\n> three\n> four\n> five\n', files: ['a.pdf'], message_id: '<x>', references: [], labels: [] }))
  core.reply('GET', /\/search\?/, (_, p) => ({ mail: p.includes('everywhere=true') && idOf(p) === 'home' ? [mail('home', 90, { folder: 'Garden', subject: 'Beans' })] : [], back_to: null, whole: true }))
  core.reply('POST', /\/chosen\/flags$/, () => true)
  core.reply('POST', /\/chosen\/move$/, (b) => ({ from: (b as { folder: string }).folder, to: (b as { to: string }).to, uids: [51], validity: 7, ids: [], count: 1 }))
  core.reply('POST', /\/chosen\/delete$/, (b) => ({ moved_to: 'Bin', moved: { from: (b as { folder: string }).folder, to: 'Bin', uids: [51], validity: 7, ids: [], count: 1 } }))
  core.reply('PUT', /drafts$/, (b) => ({ ...(b as object), updated_at: 1, on_server: false }))
})

describe('several mailboxes', () => {
  it('are one list, newest first, and each inbox is asked for once', async () => {
    await show()
    expect(listed()).toEqual(['Subject 4', 'Subject 3', 'Subject 2', 'Subject 1'])
    expect(core.all('GET', /home\/messages\?folder=INBOX&many=50$/).length).toBe(core.all('GET', /work\/messages\?folder=INBOX&many=50$/).length)
    expect(screen.getByRole('button', { name: /^All inboxes/ }).textContent).toContain('1')
  })
  it('show what one of them could give when another cannot be read, and say so', async () => {
    core.reply('GET', /work\/messages\?.*fresh/, () => new Refusal(502, 'mail', 'The server did not answer.'))
    await show()
    expect(listed()).toHaveLength(4)
    expect(screen.getByText(/Work: The server did not answer/)).toBeTruthy()
  })
  it('say once why one of them cannot be read, when its folders cannot either', async () => {
    core.reply('GET', /work\/(messages\?.*fresh|folders)/, () => new Refusal(502, 'mail', 'The server did not answer.'))
    await show()
    expect(screen.getAllByText(/The server did not answer/)).toHaveLength(1)
  })
})

describe('messages chosen together', () => {
  it('are chosen with Ctrl and with Shift, and nothing is opened by it', async () => {
    await show()
    await press(/^Person 4/, { ctrlKey: true })
    await press(/^Person 1/, { shiftKey: true })
    expect(chosen()).toBe(4)
    expect(screen.getByText('4 chosen')).toBeTruthy()
    expect(core.all('GET', /\/messages\/\d/)).toHaveLength(0)
  })
  it('are changed by one request for each of their folders', async () => {
    await show()
    await press(/^Person 4/, { ctrlKey: true })
    await press(/^Person 1/, { shiftKey: true })
    await press('Move them to the archive')
    const moves = core.all('POST', /move/)
    expect(moves.map((m) => m.body)).toEqual(expect.arrayContaining([{ folder: 'INBOX', validity: 7, uids: [3, 1], to: 'Put away' }, { folder: 'INBOX', validity: 7, uids: [4, 2], to: 'Put away' }]))
    expect(moves).toHaveLength(2)
    expect(listed()).toEqual([])
  })
  it('by the keyboard: Space, Shift with an arrow, Ctrl+A, and Escape lets go', async () => {
    await show()
    const row = () => document.querySelectorAll<HTMLElement>('[data-id] > .d-row')
    row()[0]!.focus()
    fireEvent.keyDown(row()[0]!, { key: ' ' }); expect(chosen()).toBe(1)
    fireEvent.keyDown(row()[0]!, { key: 'ArrowDown', shiftKey: true }); expect(chosen()).toBe(2)
    fireEvent.keyDown(row()[1]!, { key: 'a', ctrlKey: true }); expect(chosen()).toBe(4)
    fireEvent.keyDown(row()[1]!, { key: 'Escape' }); expect(chosen()).toBe(0)
  })
  it('are asked about first where deleting is for good', async () => {
    mails = [mail('home', 1, { folder: 'Bin' }), mail('home', 2, { folder: 'Bin' })]
    await show('/email/home/Bin')
    await press(/^Person 2/, { ctrlKey: true }); await press(/^Person 1/, { ctrlKey: true })
    await press('Delete them for good…')
    expect(core.all('POST', /delete/)).toHaveLength(0)
    await press('Delete for good')
    expect(core.last('POST', /chosen\/delete/).body).toEqual({ folder: 'Bin', validity: 7, uids: [2, 1] })
  })
})

describe('the search', () => {
  it('goes through what is listed as one types, and through the server with Enter', async () => {
    await show('/email/home/INBOX')
    const box = screen.getByRole('searchbox')
    fireEvent.change(box, { target: { value: 'subject 3' } }); await settle(5)
    expect(listed()).toEqual(['Subject 3'])
    expect(core.all('GET', /search/)).toHaveLength(0)
    fireEvent.keyDown(box, { key: 'Enter' }); await settle(5)
    expect(core.all('GET', /search/).map((a) => folderOf(a.path))).toEqual(['INBOX'])
    expect(screen.getAllByText(/Nothing found/).length).toBeGreaterThan(0)
  })
  it('looks everywhere but in what was thrown away, when asked', async () => {
    await show('/email/home/INBOX')
    const box = screen.getByRole('searchbox')
    fireEvent.change(box, { target: { value: 'beans' } }); fireEvent.keyDown(box, { key: 'Enter' }); await settle(5)
    await press('Search everywhere')
    // The core goes through every folder in one sign-in.
    expect(core.all('GET', /search/).map((a) => a.path.includes('everywhere=true'))).toEqual([false, true])
    expect(listed()).toEqual(['Beans'])
  })
  it('takes its words from the address, for all the mail of every account, once', async () => {
    await show('/email?q=beans')
    expect((screen.getByRole('searchbox') as HTMLInputElement).value).toBe('beans')
    expect(core.all('GET', /search.*everywhere=true/).map((a) => idOf(a.path)).sort()).toEqual(['home', 'work'])
    expect(listed()).toEqual(['Beans'])
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: '' } }); await settle(5)
    expect((screen.getByRole('searchbox') as HTMLInputElement).value).toBe('')
    expect(core.all('GET', /search/)).toHaveLength(2)
  })
  it('is not made again by the way back or a page loaded again, but by the same search opened again', async () => {
    let where = '', to: NavigateFunction
    function Here() { const l = useLocation(); where = l.pathname + l.search; to = useNavigate(); return null }
    const go = async (how: () => unknown) => { await act(async () => { await how() }); await settle(10) }
    render(<MemoryRouter initialEntries={['/email?q=beans']}><Here /><Email /></MemoryRouter>); await settle(10)
    expect(where).toBe('/email/all')
    expect(core.all('GET', /search/)).toHaveLength(2)
    await go(() => to('/email/home/INBOX'))
    await go(() => to(-1))
    expect(core.all('GET', /search/)).toHaveLength(2)
    expect((screen.getByRole('searchbox') as HTMLInputElement).value).toBe('')
    await go(() => to('/email?q=beans'))
    expect(core.all('GET', /search/)).toHaveLength(4)
    expect(listed()).toEqual(['Beans'])
  })
  it('of one account looks through that account only', async () => {
    await show('/email/home?q=beans')
    expect(new Set(core.all('GET', /search/).map((a) => idOf(a.path)))).toEqual(new Set(['home']))
    expect(listed()).toEqual(['Beans'])
  })
})

describe('the line of addresses', () => {
  const PEOPLE = [{ name: 'Sam Rivera', address: 'sam@example.com.au' }, { name: 'Samira', address: 'samira@example.org' }]
  let line = ''
  function Line() { const [v, setV] = useState(''); line = v; return <To value={v} onChange={setV} label="To" /> }
  const box = () => screen.getByRole<HTMLInputElement>('combobox')
  const type = async (value: string) => { fireEvent.change(box(), { target: { value } }); await settle(250) }
  /** Whether the key was left to the browser. */
  const press = (key: string, how: object = {}) => fireEvent.keyDown(box(), { key, ...how })
  beforeEach(() => { line = ''; core.reply('GET', /^\/email\/people\?/, (_, p) => { const q = decodeURIComponent(/q=([^&]*)/.exec(p)![1]!).toLowerCase(); return PEOPLE.filter((x) => `${x.name} ${x.address}`.toLowerCase().includes(q)) }) })

  it('takes the first who is offered with Tab, and nobody with Shift+Tab, which goes back', async () => {
    render(<Line />)
    await type('sam')
    expect(press('Tab', { shiftKey: true })).toBe(true)
    expect(line).not.toContain('sam@example.com.au')
    expect(press('Tab')).toBe(false)
    expect(line).toContain('sam@example.com.au')
    expect(box().value, 'they are a chip now, and the line is free for the next').toBe('')
  })
  it('leaves an address that is whole as it was typed, though a longer one begins with it', async () => {
    render(<Line />)
    await type('sam@example.com')
    expect(screen.queryAllByRole('option', { selected: true })).toEqual([])
    press('Enter')
    expect(people(line).map((p) => p.address)).toEqual(['sam@example.com'])
    await type('sam@example.com')
    press('ArrowDown'); press('Enter')
    expect(people(line).map((p) => p.address), 'the longer one is an arrow away').toEqual(['sam@example.com', 'sam@example.com.au'])
  })
  it('has somebody taken out again with Backspace', async () => {
    render(<Line />)
    await type('sam@example.com, '); await type('bo@example.com, ')
    expect(people(line)).toHaveLength(2)
    press('Backspace')
    expect(people(line).map((p) => p.address)).toEqual(['sam@example.com'])
  })
})

describe('a message', () => {
  it('shows who sent it by name, folds what it quotes, and says where its files are', async () => {
    await show('/email/home/INBOX?m=home%2FINBOX%2F3')
    const page = within(screen.getByRole('article'))
    expect(page.getByText('Person 3')).toBeTruthy()
    expect(page.getAllByText('p3@example.com').length).toBeGreaterThan(0)
    expect(document.querySelector<HTMLDetailsElement>('.mail__quoted')!.open).toBe(false)
    expect(page.getByText('a.pdf')).toBeTruthy()
  })
  it('is not marked read by being opened, unless the person wants that', async () => {
    await show('/email/home/INBOX?m=home%2FINBOX%2F3')
    expect(core.all('POST', /flags/)).toHaveLength(0)
  })
  it('is answered with a letter, from the mailbox it came to', async () => {
    await show('/email/all/inbox?m=work%2FINBOX%2F4')
    fireEvent.keyDown(document.querySelector('.mail__open')!, { key: 'r' }); await settle(5)
    expect(screen.getByRole('combobox', { name: 'To: p4@example.com' })).toBeTruthy()
    expect(screen.getByRole<HTMLSelectElement>('combobox', { name: 'From' }).value).toBe('work')
  })
  it('is still the one that is answered when it is written from another account, with a model too', async () => {
    useProviders.setState({ providers: [] })
    useLocal.setState({ list: { models: [{ id: 'small', state: 'unloaded' }], engine: {} } as never })
    core.reply('POST', /\/help$/, () => ({ text: 'Yes.', model: 'small' }))
    await show('/email/all/inbox?m=work%2FINBOX%2F4')
    fireEvent.keyDown(document.querySelector('.mail__open')!, { key: 'r' }); await settle(5)
    fireEvent.change(screen.getByRole('combobox', { name: 'From' }), { target: { value: 'home' } }); await settle(5)
    await press(/^Help me write/)
    await press('Write it')
    const asked = core.last('POST', /\/help$/)
    expect(idOf(asked.path)).toBe('home')
    expect(asked.body).toMatchObject({ of: 'work', folder: 'INBOX', uid: 4 })
  })
  it('is not sent to a word that is no address', async () => {
    await show('/email/home/INBOX')
    await press('Write')
    const to = screen.getByRole('combobox', { name: 'To' })
    fireEvent.change(to, { target: { value: 'sam@example.com, ros, ' } })
    fireEvent.change(screen.getByRole('textbox', { name: 'Subject' }), { target: { value: 'Hi' } })
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Send' }).disabled).toBe(true)
    await press('Take ros out of To')
    expect(screen.getByRole<HTMLButtonElement>('button', { name: 'Send' }).disabled).toBe(false)
  })
})

describe('words', () => {
  it('finds the people in an address line, whatever their names hold', () => {
    expect(people('"Nair, Priya" <priya@example.org>, sam@example.org; Ana <a@b.c>')).toEqual([{ name: 'Nair, Priya', address: 'priya@example.org' }, { name: '', address: 'sam@example.org' }, { name: 'Ana', address: 'a@b.c' }])
  })
  it('cuts a very long account name within a sentence, and never through a letter', () => {
    expect(calledIn('Home')).toBe('Home')
    expect(calledIn('🌱'.repeat(41))).toBe(`${'🌱'.repeat(39)}…`)
  })
  it('always has something to call a message by', () => {
    expect([titleOf(''), titleOf('Re: '), titleOf('Re: Beans')]).toEqual(['(no subject)', 'Re: (no subject)', 'Re: Beans'])
  })
  it('parts what is said from what is quoted', () => {
    expect(pieces('Yes.\n\n> Will you?\n> Sam').map((p) => p.kind)).toEqual(['said', 'quoted'])
  })
  it('makes links of addresses, without the full stop after them', () => {
    expect(linked('See https://example.org/a.').filter((p) => typeof p !== 'string')).toEqual([{ web: 'https://example.org/a' }])
  })
  it('puts a conversation on one line under its newest, and says who is in it', () => {
    const [a, b, c] = [mail('home', 3, { thread: 't', from: 'Ana Pop <ana@x.y>' }), mail('home', 2), mail('home', 1, { thread: 't', from: 'Me <home@example.com>' })]
    expect(inRows([a!, b!, c!], true).map((r) => r.all.map((m) => m.uid))).toEqual([[3, 1], [2]])
    expect(inRows([a!, b!, c!], false)).toHaveLength(3)
    expect(voices([a!, c!], new Set(['home@example.com']))).toBe('you, Ana')
  })
})
