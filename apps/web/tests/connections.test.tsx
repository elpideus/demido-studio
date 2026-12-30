/* What the person sees of the core's keeping of accounts and bots: how each stands, what was missed, what was scheduled
   and is late, and what a bot's messages became. */
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { look, onCoreEvent } from '@/data/core'
import { draftNames, dropDraft, setDraft } from '@/data/drafts'
import { useToasts } from '@/data/toasts'
import { filled, joined } from '@/features/messages/gaps'
import type { Chat, Line } from '@/features/messages/conversation'
import { feature } from '@/features/messages'
import { useUnsent } from '@/features/messages/outbox'
import { FakeCore, LATER, Refusal, settle } from './fake-core'

let core: FakeCore
const line = (id: string, at: number, more: Partial<Line> = {}): Line => ({ chat: 'a', id, from_id: 'x', from_name: 'X', mine: false, text: `Said ${id}`, at, media: null, file: false, quote: null, reactions: [], edited: false, deleted: false, forwarded: false, state: null, extra: null, starred: false, pinned: false, ...more })
const chat = (id: string): Chat => ({ account: 'x', id, name: `Chat ${id}`, kind: 'direct', place: null, last_at: 1, last_text: '', unread: 0, pinned: false, archived: false, muted_until: 0, about: null, members: null, marked: false, extra: null })
let n = 0
type Stands = { state: string; since?: number; why?: string | null; again_at?: number | null; tries?: number }
const standing = (s: Stands) => ({ since: 1, why: null, again_at: null, tries: 2, ...s })
let accounts: Record<string, unknown>[] = []
let bots: Record<string, unknown>[] = []
/** Another id each time: how long one has been away is remembered. */
const account = (s: Stands | null, more: object = {}) => ({ id: `acc${++n}`, service: 'whatsapp', name: 'Me', handle: `+${n}`, state: 'linked', step: null, running: s?.state === 'connected', problem: s?.why ?? null, connection: s && standing(s), send_read: true, created_at: 1, ...more })
const show = async (service = 'whatsapp') => { const page = render(<MemoryRouter initialEntries={[`/messages/${service}`]}><Routes><Route path="/messages/*" element={<feature.Page />} /></Routes></MemoryRouter>); await settle(10); return page }
const said = () => document.querySelector('.std__text')?.textContent?.replace(/\s+/g, ' ').trim() ?? null
const tells = async (kind: string, subject: unknown, data: Record<string, unknown>) => { act(() => core.news.tells(kind, subject as string, data)); await settle(60) }
const press = async (name: string | RegExp) => { fireEvent.click(screen.getByRole('button', { name })); await settle(20) }

beforeAll(async () => { core = new FakeCore(); onCoreEvent('nothing', () => {}); await look(); await settle() })
beforeEach(() => {
  core = new FakeCore()
  for (const name of draftNames('')) dropDraft(name)
  useUnsent.setState({}, true)
  useToasts.setState({ toasts: [] })
  accounts = []; bots = []
  core.reply('GET', /^\/linked\/[^/]+\//, () => [])
  core.reply('GET', /^\/events/, () => [])
  core.reply('GET', /^\/linked$/, () => accounts)
  core.reply('GET', /^\/bots$/, () => bots)
  core.reply('GET', /^\/bots\/[^/]+\/messages$/, () => [])
  core.reply('GET', /^\/linked\/[^/]+\/chats$/, () => [chat('a'), chat('b')])
  core.reply('GET', /presence/, () => null)
  core.reply('POST', /(read|typing)$/, () => true)
})
afterEach(() => vi.useRealTimers())

describe('how an account stands', () => {
  it('is not said while it is connected, nor when it is away for a moment', async () => {
    accounts = [account({ state: 'connected' })]
    await show()
    expect(said()).toBeNull()
    await tells('linked.connection', accounts[0].id, standing({ state: 'waiting', since: Date.now(), again_at: Date.now() + 5000, tries: 1 }))
    expect(said()).toBeNull()
    await tells('linked.connection', accounts[0].id, standing({ state: 'connected', since: Date.now() }))
    expect(said()).toBeNull()
  })

  it('is said once it is away for longer, and counts down to the next try', async () => {
    accounts = [account({ state: 'connected' })]
    await show()
    vi.useFakeTimers({ now: Date.now() })
    act(() => core.news.tells('linked.connection', accounts[0].id as string, standing({ state: 'waiting', since: Date.now(), why: 'The line broke.', again_at: Date.now() + 40_000, tries: 1 })))
    act(() => { vi.advanceTimersByTime(3000) })
    expect(said()).toBeNull()
    act(() => { vi.advanceTimersByTime(1500) })
    expect(said()).toBe('Not connected. Demido tries again in 36 seconds.')
    act(() => { vi.advanceTimersByTime(1000) })
    act(() => { vi.advanceTimersByTime(1000) })
    expect(said()).toMatch(/in 34 seconds/)
    act(() => { vi.advanceTimersByTime(1000 * 60) })
    act(() => { vi.advanceTimersByTime(1000 * 60) })
    expect(said()).toMatch(/in a moment/)
  })

  it('offers to connect now', async () => {
    accounts = [account({ state: 'waiting', again_at: Date.now() + 200_000 })]
    core.reply('POST', /connect$/, () => LATER)
    await show()
    expect(said()).toMatch(/tries again in 3 minutes/)
    await press('Connect now')
    expect(core.last('POST', /connect$/).path).toBe(`/linked/${accounts[0].id}/connect`)
    await core.last('POST', /connect$/).answer(accounts[0])
    // Made now: the line stays while it is, and goes when it is connected.
    await tells('linked.connection', accounts[0].id, standing({ state: 'connecting' }))
    expect(said()).toMatch(/connecting to WhatsApp now/)
    await tells('linked.connection', accounts[0].id, standing({ state: 'connected' }))
    expect(said()).toBeNull()
  })

  it('says what to unlock: the vault, or the keyring', async () => {
    accounts = [account({ state: 'locked', why: 'The vault is locked.' })]
    const page = await show()
    expect(said()).toMatch(/in the vault, which is locked\. Unlock the vault/)
    expect(screen.getByRole('button', { name: 'Unlock…' })).toBeTruthy()
    page.unmount()
    accounts = [account({ state: 'locked', why: 'No answer.', again_at: Date.now() + 60_000 })]
    await show()
    act(() => core.news.tells('linked.changed', accounts[0].id as string)); await settle(60)
    expect(said()).toMatch(/keyring, which did not give it\..*looks again in (60|59) seconds/)
  })

  it('gives the service’s reason when it was refused', async () => {
    accounts = [account({ state: 'refused', why: 'Discord does not take this token any more.' })]
    await show()
    expect(said()).toBe('Not connected. Discord does not take this token any more.')
    expect(screen.getByRole('button', { name: 'Connect now' })).toBeTruthy()
  })

  it('offers to link again when its service ended the link, and keeps what was typed', async () => {
    const gone = account({ state: 'refused', why: 'WhatsApp unlinked this device.' }, { state: 'gone', handle: '+39' })
    accounts = [gone]
    core.reply('DELETE', /^\/linked\//, () => { accounts = []; return true })
    await show()
    expect(said()).toMatch(/^This link has ended\. WhatsApp unlinked this device\./)
    setDraft(`chat/${gone.id}/a/`, '', 'half a word')
    await press('Link again…')
    fireEvent.click(screen.getAllByRole('button', { name: 'Link again' }).at(-1)!); await settle(20)
    expect(core.all('DELETE', new RegExp(`^/linked/${gone.id}$`))).toHaveLength(1)
    expect(screen.getByText('Use WhatsApp in Demido')).toBeTruthy()
    accounts = [account({ state: 'connected' }, { handle: '+39' })]
    await tells('linked.linked', accounts[0].id, {})
    fireEvent.click(screen.getAllByText('Chat a')[0]); await settle(10)
    expect(document.querySelector<HTMLTextAreaElement>('textarea.d-composer__input')!.value).toBe('half a word')
  })

  it('says that an account the phone linked is here already', async () => {
    accounts = [account({ state: 'connected' }, { name: 'Ada' })]
    await show()
    await tells('linked.twice', 'l-2', { service: 'telegram', said: 'Not of this app.' })
    await tells('linked.twice', 'l-2', { service: 'whatsapp', said: 'Ada is in Demido already, so this account was not linked a second time.' })
    expect(useToasts.getState().toasts.filter((t) => !t.leaving).map((t) => t.text)).toEqual(['Ada is in Demido already, so this account was not linked a second time.'])
  })

  it('says which, where there are several, and marks it where they are listed', async () => {
    accounts = [account({ state: 'connected' }, { name: 'Home' }), account({ state: 'waiting', again_at: null }, { name: 'Work' })]
    await show()
    expect(said()).toBeNull()
    expect(screen.getAllByLabelText('Not connected').length).toBeGreaterThan(0)
    await press(/Account: Home/)
    fireEvent.click(screen.getByText('Work')); await settle(20)
    expect(said()).toBe('Work is not connected. Demido is connecting again.')
  })
})

describe('bots', () => {
  it('say how they stand and what became of what they sent', async () => {
    bots = [{ id: 'b1', service: 'telegram', name: 'Heron bot', code: null, owner: 'me', owner_name: 'Me', session_id: null, token: null, running: false, problem: 'No.', connection: standing({ state: 'refused', why: 'Telegram does not know this token.' }), created_at: 1 }]
    core.reply('GET', /^\/bots\/b1\/messages$/, () => [['in', 'answered', 'Hello?'], ['out', 'sent', 'Hello.'], ['out', 'failed', 'More.'], ['out', 'unknown', 'And more.']].map(([way, state, text], i) => ({ bot: 'b1', chat: 'c', way, from: 'Me', text, state, at: i + 1 })))
    core.reply('POST', /connect$/, () => bots[0])
    await show('telegram')
    expect(screen.getAllByLabelText('Not connected')).toHaveLength(1)
    fireEvent.click(screen.getByRole('button', { name: /Bots/ })); await settle(20)
    expect(said()).toBe('Not connected. Telegram does not know this token.')
    expect([...document.querySelectorAll('.bot__became')].map((x) => x.textContent)).toEqual(['Not sent', 'Not known whether it arrived'])
    await press('Connect now')
    expect(core.all('POST', /^\/bots\/b1\/connect$/)).toHaveLength(1)
    await tells('bot.connection', 'b1', standing({ state: 'connected' }))
    expect(said()).toBeNull()
  })
})

describe('messages that are missing', () => {
  const thread = () => [...document.querySelectorAll('.wa__thread .wa__text, .gap')].map((x) => (x.classList.contains('gap') ? '—' : x.textContent!.replace('Said ', '')))
  const openWith = async (lines: Line[]) => {
    accounts = [account({ state: 'connected' })]
    core.reply('GET', /chats\/a\/messages/, () => lines)
    await show()
    fireEvent.click(screen.getAllByText('Chat a')[0]); await settle(20)
  }

  it('are said where they are, and come there', async () => {
    await openWith([line('1', 1000, { gap: true }), line('5', 5000), line('6', 6000)])
    expect(thread()).toEqual(['1', '—', '5', '6'])
    core.reply('GET', /messages.*before=/, () => [line('3', 3000), line('4', 4000)])
    await press('Load them')
    expect(core.last('GET', /messages.*before=/).path).toMatch(/before=5000$/)
    // The page did not reach the gap's other end: there is more.
    expect(thread()).toEqual(['1', '—', '3', '4', '5', '6'])
    core.reply('GET', /messages.*before=/, () => [line('1', 1000), line('2', 2000)])
    await press('Load them')
    expect(core.last('GET', /messages.*before=/).path).toMatch(/before=3000$/)
    expect(thread()).toEqual(['1', '2', '3', '4', '5', '6'])
  })

  it('are asked of the phone, or can be tried again', async () => {
    await openWith([line('1', 1000, { gap: true }), line('5', 5000)])
    core.reply('GET', /messages.*before=/, () => new Refusal(502, 'unreachable', 'No.'))
    await press('Load them')
    expect(screen.getByText(/could not be loaded/)).toBeTruthy()
    core.reply('GET', /messages.*before=/, () => [])
    await press('Try again')
    expect(screen.getByText(/Asked of your phone/)).toBeTruthy()
  })

  it('load by themselves when they come into view', async () => {
    const seen: (() => void)[] = []
    const was = globalThis.IntersectionObserver
    globalThis.IntersectionObserver = class { constructor(private how: (e: unknown[]) => void) {} observe(el: Element) { if (el.classList.contains('gap')) seen.push(() => this.how([{ isIntersecting: true, target: el }])) } unobserve() {} disconnect() {} } as never
    try {
      await openWith([line('1', 1000, { gap: true }), line('5', 5000)])
      core.reply('GET', /messages.*before=/, () => [line('1', 1000), line('2', 2000)])
      expect(core.all('GET', /before=/)).toHaveLength(0)
      act(() => seen.forEach((s) => s())); await settle(20)
      expect(thread()).toEqual(['1', '2', '5'])
    } finally { globalThis.IntersectionObserver = was }
  })

  it('are looked for where the newest no longer meet the older ones shown', () => {
    const now = Array.from({ length: 60 }, (_, i) => line(`n${i}`, 10_000 + i))
    expect(joined([line('1', 1), line('2', 2)], now).slice(0, 2).map((l) => l.gap ?? false)).toEqual([false, true])
    expect(joined([line('2', 2), now[0]], now)[0].gap).toBeUndefined()
    expect(joined([line('1', 1)], now.slice(0, 10))[0].gap).toBeUndefined()
    expect(filled([line('10', 5), line('9', 5)], [line('8', 5)]).map((l) => l.id)).toEqual(['8', '9', '10'])
  })
})

describe('a scheduled message', () => {
  const later = (state: string, more: object = {}) => ({ chat: 'b', id: 's1', at: Date.now() - 7_200_000, text: 'Happy birthday', carries: null, state, problem: null, ...more })

  it('that is late is seen without opening its chat, and is sent or deleted by the person', async () => {
    accounts = [account({ state: 'connected' })]
    let kept = [later('waiting')]
    core.reply('GET', /\/scheduled$/, () => kept)
    await show()
    expect(screen.queryByLabelText('A scheduled message waits for you')).toBeNull()
    kept = [later('late')]
    await tells('linked.schedule_late', accounts[0].id, { chat: 'b', id: 's1' })
    expect(screen.getByLabelText('A scheduled message waits for you')).toBeTruthy()
    fireEvent.click(screen.getAllByText('Chat b')[0]); await settle(20)
    expect(screen.getByText('A scheduled message is late. Send it now, or delete it?')).toBeTruthy()
    core.reply('POST', /scheduled\/s1\/send$/, () => { kept = [later('sent')]; return true })
    await press('Send now'); await settle(60)
    await tells('linked.scheduled', accounts[0].id, { chat: 'b', id: 's1', state: 'sent' })
    expect(screen.queryByText(/A scheduled message is late/)).toBeNull()
    expect(screen.queryByLabelText('A scheduled message waits for you')).toBeNull()
  })

  it('says how it stands in each state', async () => {
    accounts = [account({ state: 'connected' })]
    core.reply('GET', /chats\/b\/scheduled$/, () => [later('waiting', { id: '1', at: Date.now() + 1e6 }), later('sending', { id: '2' }), later('failed', { id: '3', problem: 'WhatsApp said no.' }), later('unknown', { id: '4' }), later('sent', { id: '5' })])
    core.reply('DELETE', /scheduled\/3$/, () => true)
    await show()
    fireEvent.click(screen.getAllByText('Chat b')[0]); await settle(20)
    await press('Look')
    const rows = [...document.querySelectorAll('.later')].map((x) => [x.getAttribute('data-state'), x.querySelector('.later__stands')?.textContent ?? '', [...x.querySelectorAll('button')].map((b) => b.textContent)])
    expect(rows).toEqual([
      ['failed', 'Not sent. WhatsApp said no.', ['Send now', 'Delete']],
      ['unknown', expect.stringMatching(/not known whether this arrived/), ['Send again', 'Remove']],
      ['sending', 'Being sent now', []],
      ['waiting', '', ['Send now', 'Delete']],
      ['sent', 'Sent', []],
    ])
    fireEvent.click(screen.getAllByRole('button', { name: 'Delete' })[0]); await settle(5)
    expect(core.all('DELETE', /chats\/b\/scheduled\/3$/)).toHaveLength(1)
  })
})

it('says why WhatsApp gave no pairing code, and offers the QR code', async () => {
  accounts = [account(null, { state: 'linking', step: { kind: 'pair_code', hint: null, show: null, problem: 'WhatsApp gave no code for this number.' } })]
  core.reply('DELETE', /^\/linked\//, () => { accounts = []; return true })
  core.reply('POST', /^\/linked$/, () => { accounts = [account(null, { state: 'linking', step: { kind: 'qr', hint: null, show: '<svg></svg>', problem: null } })]; return accounts[0] })
  await show()
  expect(screen.getByText('WhatsApp gave no code for this number.')).toBeTruthy()
  await press('Use the QR code')
  expect(core.last('POST', /^\/linked$/).body).toEqual(expect.objectContaining({ service: 'whatsapp', phone: null }))
  expect(screen.getByRole('img', { name: 'The QR code to scan' })).toBeTruthy()
})
