/* What needs the person is said once, where they are not looking already, and can be read again (DECISIONS I48); the home
   screen's cards, "Show the desktop", and the dock's pages under a finger (I28, I29); the desktop app's key (F49). */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { look } from '@/data/core'
import { newTalk, useNow, useTalk, type Need, type Recent, type Working } from '@/data/desk'
import { untilMorning, startNotices, useNotices, type Notice, type NoticesChange, type NoticesNow } from '@/data/notices'
import { usePlaces } from '@/data/places'
import { useReal } from '@/data/real-sessions'
import { useSettings } from '@/data/settings'
import { useAskKey } from '@/data/shell'
import { useToasts } from '@/data/toasts'
import { useAsking } from '@/desktop/asking'
import { Desktop } from '@/desktop/Desktop'
import { focus, open, useDesk, useViews, showDesktop } from '@/desktop/store'
import { useRecent } from '@/features/files/recent'
import { FakeCore, LATER, settle } from './fake-core'

let core: FakeCore
let kept: NoticesNow
const wins = () => useDesk.getState().wins
const front = () => [...wins()].sort((a, b) => b.z - a.z)[0]!
const toasts = () => useToasts.getState().toasts.map((t) => (t.title ? `${t.title}: ${t.text}` : t.text))
const notice = (seq: number, more: Partial<Notice> = {}): Notice => ({ seq, at: Date.now(), kind: 'question', title: 'Trip to Lisbon', text: `Delete file ${seq}`, path: '/sessions/a', waits: false, ...more })
const comes = async (n: Notice, quiet = false) => { await act(async () => core.news.tells('notice.new', null, { ...n, quiet })); await settle(300) }
/** The window has the keys, or another program has. */
const inFront = (yes: boolean) => { vi.spyOn(document, 'hasFocus').mockReturnValue(yes) }
const setting = (id: string, value: unknown) => ({ [id]: { def: { id, section: 'x', label: id, desc: '', details: null, kind: { type: 'text' }, default: '', built: true }, value, changed: false } })
const has = (more: Partial<{ working: Working[]; needs: Need[]; needs_in_all: number; recent: Recent[] }>) => act(() => useNow.setState({ now: { working: [], needs: [], needs_in_all: more.needs?.length ?? 0, unread: {}, recent: [], ...more } }))

async function desktop(more: object = {}, size = { w: 1600, h: 900 }) {
  Object.defineProperties(HTMLElement.prototype, { clientWidth: { configurable: true, get: () => size.w }, clientHeight: { configurable: true, get: () => size.h } })
  useSettings.setState((s) => ({ core: { ...s.core, ...more } }) as never)
  window.location.hash = '#/files'
  render(<Desktop />)
  await settle(40)
}
const bell = () => screen.getByRole('button', { name: /^Notices/ })
const openBell = async () => { fireEvent.click(bell()); await settle(30); return screen.getByRole('dialog', { name: 'Notices' }) }

beforeEach(async () => {
  vi.restoreAllMocks()
  Object.assign(Element.prototype, { scrollIntoView: () => {} })
  kept = { notices: [], seen: 0, quiet_until: 0 }
  core = new FakeCore()
  core.reply('GET', /./, () => LATER)
  core.reply('GET', /^\/health$/, () => ({ status: 'ok', version: '0.0.0' }))
  core.reply('GET', /^\/settings\/server\.address$/, () => ({}))
  core.reply('GET', /^\/desktop\//, () => ({ layout: null }))
  core.reply('GET', /^\/notices$/, () => kept)
  core.reply('PUT', /^\/notices$/, (body) => {
    const c = body as NoticesChange
    if (c.seen) kept = { ...kept, seen: c.seen }
    if (c.clear) kept = { ...kept, notices: kept.notices.filter((n) => n.seq > c.clear!) }
    if (c.take_off) kept = { ...kept, notices: kept.notices.filter((n) => n.seq !== c.take_off) }
    if (c.quiet_minutes !== undefined) kept = { ...kept, quiet_until: c.quiet_minutes ? Date.now() + c.quiet_minutes * 60_000 : 0 }
    return kept
  })
  localStorage.clear()
  useDesk.setState({ wins: [], kinds: {}, area: { w: 1600, h: 900 }, ready: false })
  useViews.setState({}, true)
  useSettings.setState({ core: setting('appearance.theme', 'system') } as never)
  useReal.setState({ list: [{ id: 'a', title: 'Trip to Lisbon', model: 'small', thinking: 'off', created_at: 1, updated_at: 1, messages: 1 }] as never, open: {} })
  useToasts.setState({ toasts: [] })
  useNotices.setState({ now: null, problem: null })
  useRecent.setState({ list: [] })
  usePlaces.setState({ places: null, problem: null })
  useNow.setState({ now: null })
  useAskKey.setState({ at: null })
  useAsking.setState({ apart: false, inside: null, voice: false })
  delete (window as { __DEMIDO_ASK_KEY__?: unknown }).__DEMIDO_ASK_KEY__
  newTalk()
  useTalk.setState({ open: false, sending: false })
  await look()
  startNotices()
  useNotices.setState({ now: kept })
})

describe('what needs the person', () => {
  it('is said once, and a press opens that very thing', async () => {
    await desktop()
    inFront(true)
    await comes(notice(4))
    expect(toasts()).toEqual(['Trip to Lisbon: Delete file 4'])
    fireEvent.click(screen.getByRole('button', { name: 'Answer' }))
    await settle(30)
    expect(wins().some((w) => w.path === '/sessions/a')).toBe(true)
  })

  it('is not said to someone who is looking at it, and is to one who is in another program', async () => {
    await desktop()
    act(() => void open('/sessions/a'))
    await settle(20)
    inFront(true)
    await comes(notice(5))
    expect(toasts()).toEqual([])
    inFront(false)
    await comes(notice(6))
    expect(toasts()).toEqual(['Trip to Lisbon: Delete file 6'])
  })

  it('is not said in the talk that shows it, nor while the person wants silence, nor twice for a call that rings', async () => {
    await desktop()
    inFront(true)
    act(() => useTalk.setState({ session: 'a', open: true }))
    await comes(notice(7))
    act(() => useTalk.setState({ session: null, open: false }))
    await comes(notice(8), true)
    // It has its own card in the window.
    await comes(notice(0, { kind: 'call', title: 'Charles', path: '/messages/whatsapp?account=a&chat=c' }))
    expect(toasts()).toEqual([])
  })
})

describe('the notices that went by', () => {
  it('are behind the bell with how many are new, seen once it is opened, and lead to what they are about', async () => {
    await desktop()
    kept = { notices: [notice(9, { waits: true }), notice(8, { kind: 'missed_call', title: 'Charles', text: 'Missed voice call on WhatsApp', path: '/messages/whatsapp?account=a&chat=c' })], seen: 8, quiet_until: 0 }
    await comes(notice(9), true)
    expect(bell().getAttribute('aria-label')).toBe('Notices, 1 new')
    const list = await openBell()
    expect(core.last('PUT', /^\/notices$/).body).toEqual({ seen: 9 })
    expect(bell().getAttribute('aria-label')).toBe('Notices')
    expect(within(list).getByText('Waits for you')).toBeTruthy()
    expect(list.querySelector('.lucide-phone-missed')).toBeTruthy()
    // The new one is still marked while the list is open.
    expect(list.querySelectorAll('[data-strong]').length).toBe(1)
    const asked: string[] = []
    const hears = (e: HashChangeEvent) => asked.push(new URL(e.newURL).hash)
    window.addEventListener('hashchange', hears)
    fireEvent.click(within(list).getByText('Missed voice call on WhatsApp'))
    await settle(30)
    window.removeEventListener('hashchange', hears)
    // The screen takes the chat out of its address once it has read which one is meant (`ui/searched.ts`).
    expect(asked[0]).toBe('#/messages/whatsapp?account=a&chat=c')
    expect(wins().some((w) => w.path.split('?')[0] === '/messages/whatsapp')).toBe(true)
  })

  it('are cleared up to what is shown, taken off one by one, and silenced for a while', async () => {
    await desktop()
    kept = { notices: [notice(3), notice(2)], seen: 3, quiet_until: 0 }
    act(() => useNotices.setState({ now: kept }))
    const list = await openBell()
    fireEvent.click(within(list).getAllByRole('button', { name: /^More for Trip/ })[0]!)
    await settle(30)
    fireEvent.click(screen.getByRole('menuitem', { name: 'Take it off this list' }))
    await settle(30)
    expect(core.last('PUT', /^\/notices$/).body).toEqual({ take_off: 3 })
    expect(within(list).queryByText('Delete file 3')).toBeNull()
    await act(async () => { await import('@/data/notices').then((m) => m.changeNotices({ quiet_minutes: 60 })) })
    expect(bell().getAttribute('aria-label')).toBe('Notices, silent')
    expect(within(list).getByText(/^Silent until/)).toBeTruthy()
    fireEvent.click(within(list).getByRole('button', { name: 'End it' }))
    await settle(20)
    expect(core.last('PUT', /^\/notices$/).body).toEqual({ quiet_minutes: 0 })
    fireEvent.click(within(list).getByRole('button', { name: 'More for the notices' }))
    await settle(30)
    fireEvent.click(screen.getByRole('menuitem', { name: 'Clear the list' }))
    await settle(30)
    expect(core.last('PUT', /^\/notices$/).body).toEqual({ clear: 2 })
    expect(within(list).getByText(/^Nothing here/)).toBeTruthy()
  })

  it('are silenced until eight in the morning, which is tomorrow’s once today’s is near', () => {
    expect(untilMorning(new Date(2026, 11, 29, 23, 0))).toBe(9 * 60)
    expect(untilMorning(new Date(2026, 11, 29, 6, 30))).toBe(90)
    expect(untilMorning(new Date(2026, 11, 29, 7, 30))).toBe(24 * 60 + 30)
  })
})

describe('the home screen', () => {
  const place = (id: string, kind: 'folder' | 'vault', name: string) => ({ id, kind, name, path: `/x/${id}`, own: false, keep_in_step: null, missing: false, obsidian: false, created_at: 0, in_step: null })
  const need = (i: number): Need => ({ kind: 'mail', of: 'home', chat: null, service: null, account: 'a@mail.example', folder: 'INBOX', uid: i, title: `Sender ${i}`, text: `Subject ${i}`, count: 1, at: i })

  it('offers sessions, notes and files together, the last first, and opens that very one', async () => {
    core.reply('GET', /^\/places$/, () => ({ places: [place('v', 'vault', 'Notes'), place('f', 'folder', 'Allotment')], home: null }))
    useRecent.setState({ list: [
      { where: 'place:v', entry: { name: 'Beans.md', path: 'garden/Beans.md', shown_as: null }, at: 300 },
      { where: 'place:f', entry: { name: 'plan.pdf', path: 'plan.pdf', shown_as: null }, at: 100 },
      // Of a folder that is no place any more.
      { where: 'place:gone', entry: { name: 'old.txt', path: 'old.txt', shown_as: null }, at: 400 },
    ] })
    await desktop()
    has({ recent: [{ session: 'a', title: 'Trip to Lisbon', at: 200, answering: false }] })
    await settle(20)
    const card = document.querySelector<HTMLElement>('.me-home__card[aria-label="Go on with"]')!
    expect([...card.querySelectorAll('.me-need b')].map((b) => b.textContent)).toEqual(['Beans', 'Trip to Lisbon', 'plan.pdf'])
    expect(card.textContent).toContain('Note in Notes')
    fireEvent.click(within(card).getByText('Beans'))
    expect(front().path).toBe('/vault/v/garden/Beans.md')
    fireEvent.click(within(card).getByText('plan.pdf'))
    expect(front().path).toBe('/files?place=f&open=plan.pdf')
  })

  it('says what is at work first, with its stop, and no card says it again', async () => {
    await desktop()
    act(() => { showDesktop(); useNow.setState({ now: { needs: [], needs_in_all: 0, unread: {}, working: [{ session: 'w', title: 'Sort the invoices', model: 'small', waits: false }], recent: [{ session: 'w', title: 'Sort the invoices', at: 300, answering: true }, { session: 'a', title: 'Trip to Lisbon', at: 200, answering: false }] } }) })
    await settle(900)
    const card = document.querySelector<HTMLElement>('.me-home__card[aria-label="Go on with"]')!
    expect([...card.querySelectorAll('b')].map((b) => b.textContent)).toEqual(['Sort the invoices', 'Trip to Lisbon'])
    expect(screen.getAllByRole('button', { name: 'Stop Sort the invoices' })).toHaveLength(1)
    expect(screen.queryByRole('region', { name: 'What Demido is doing' })).toBeNull()
  })

  it('draws a session that waits for the person as waiting, not as at work', async () => {
    await desktop()
    const recent = ['a', 'b'].map((session, i) => ({ session, title: `Trip ${session}`, at: 200 - i, answering: true }))
    has({ recent, working: [{ session: 'a', title: 'Trip a', model: 'small', waits: true }, { session: 'b', title: 'Trip b', model: 'small', waits: false }] })
    await settle(900)
    const card = document.querySelector<HTMLElement>('.me-home__card[aria-label="Go on with"]')!
    expect([...card.querySelectorAll('.d-glyph')].map((g) => g.getAttribute('data-glyph'))).toEqual(['task-needs-input', 'task-running'])
  })

  it('shows a few of many, and the rest when asked', async () => {
    await desktop()
    has({ needs: Array.from({ length: 12 }, (_, i) => need(i)), needs_in_all: 40 })
    const card = document.querySelector<HTMLElement>('.me-home__card[aria-label="Needs you"]')!
    expect([card.querySelectorAll('.me-need').length, card.querySelector('h2 span')!.textContent]).toEqual([4, '40'])
    expect(card.textContent).not.toContain('28 more in')
    fireEvent.click(within(card).getByText('Show 8 more'))
    expect(card.querySelectorAll('.me-need').length).toBe(12)
    expect(card.textContent).toContain('28 more in your chats, your mail and your sessions')
    fireEvent.click(within(card).getByText('Subject 7'))
    expect(front().path).toBe('/email/home/INBOX?m=home%2FINBOX%2F7')
  })

  it('names the account where two rows would read the same, and only there', async () => {
    const chat = (of: string, account: string, title = 'Charles'): Need => ({ kind: 'chat', of, chat: 'c', service: 'telegram', account, title, text: 'Charles asks for a secret chat', count: 1, at: 1 })
    await desktop()
    has({ needs: [chat('1', '@mira'), chat('2', '@mira_work'), chat('3', '@mira', 'Anna'), chat('4', 'Mira', 'Choir'), { ...chat('5', 'Mira', 'Choir'), service: 'whatsapp' }] })
    fireEvent.click(within(document.querySelector<HTMLElement>('.me-home__card[aria-label="Needs you"]')!).getByText('Show 1 more'))
    const said = [...document.querySelectorAll('.me-home__card[aria-label="Needs you"] small')].map((s) => s.textContent)
    expect(said).toEqual(['@mira · Charles asks for a secret chat', '@mira_work · Charles asks for a secret chat', 'Charles asks for a secret chat', 'Telegram · Charles asks for a secret chat', 'WhatsApp · Charles asks for a secret chat'])
  })

  it('is shown by a press in the dock, which then brings the windows back', async () => {
    await desktop()
    act(() => { open('/files'); open('/schedules', { fresh: true }) })
    const up = () => wins().filter((w) => !w.minimized).length
    const before = up()
    fireEvent.click(screen.getByRole('button', { name: 'Show the desktop' }))
    expect(up()).toBe(0)
    fireEvent.click(screen.getByRole('button', { name: 'Bring the windows back' }))
    expect(up()).toBe(before)
    // Put down one by one, they come back too.
    act(() => useDesk.setState({ wins: wins().map((w) => ({ ...w, minimized: true })) }))
    fireEvent.click(screen.getByRole('button', { name: 'Bring the windows back' }))
    expect(up()).toBe(before)
  })
})

describe('the dock under a finger', () => {
  it('turns its page with a swipe along it, once each time, and not with one across it', async () => {
    Object.defineProperties(HTMLElement.prototype, { offsetHeight: { configurable: true, get: () => 200 }, offsetWidth: { configurable: true, get: () => 200 } })
    await desktop({}, { w: 1600, h: 720 })
    const dock = screen.getByRole('navigation', { name: 'Demido Studio' })
    const page = () => within(dock).getByRole('group', { name: /^Page/ }).getAttribute('aria-label')
    const first = page()
    // It begins with the page of the app in front.
    const n = Number(/^Page (\d+) of/.exec(first!)![1])
    const swipe = (to: { x: number; y: number }[], pointerType = 'touch') => {
      fireEvent.pointerDown(dock, { pointerType, clientX: 20, clientY: 300, isPrimary: true })
      for (const p of to) fireEvent.pointerMove(dock, { pointerType, clientX: p.x, clientY: p.y })
      fireEvent.pointerUp(dock, { pointerType })
    }
    swipe([{ x: 120, y: 280 }])
    expect(page()).toBe(first)
    swipe([{ x: 22, y: 200 }], 'mouse')
    expect(page()).toBe(first)
    swipe([{ x: 22, y: 250 }, { x: 22, y: 150 }, { x: 22, y: 50 }])
    expect(page()).toBe(first!.replace(`Page ${n}`, `Page ${n + 1}`))
    swipe([{ x: 22, y: 380 }])
    expect(page()).toBe(first)
  })

  it('turns with the small steps of a touchpad as with one of a wheel', async () => {
    Object.defineProperties(HTMLElement.prototype, { offsetHeight: { configurable: true, get: () => 200 }, offsetWidth: { configurable: true, get: () => 200 } })
    await desktop({}, { w: 1600, h: 720 })
    const dock = screen.getByRole('navigation', { name: 'Demido Studio' })
    const n = () => Number(/^Page (\d+) of/.exec(within(dock).getByRole('group', { name: /^Page/ }).getAttribute('aria-label')!)![1])
    const first = n()
    await settle(170)
    for (let i = 0; i < 5; i++) fireEvent.wheel(dock, { deltaY: 9 })
    expect(n()).toBe(first + 1)
    await settle(170)
    fireEvent.wheel(dock, { deltaY: -100 })
    expect(n()).toBe(first)
    // Begun and left: it does not count towards the next.
    await settle(420)
    fireEvent.wheel(dock, { deltaY: 30 })
    await settle(420)
    fireEvent.wheel(dock, { deltaY: 30 })
    expect(n()).toBe(first)
  })
})

describe('the desktop app’s key for the whole computer', () => {
  const tells = (at: object) => act(() => { Object.assign(window, { __DEMIDO_ASK_KEY__: at }); window.dispatchEvent(new CustomEvent('demido:ask-key', { detail: at })) })
  it('opens the place to ask, and pressed again leaves it open', async () => {
    await desktop()
    for (let i = 0; i < 2; i++) {
      act(() => void window.dispatchEvent(new CustomEvent('demido:ask')))
      await settle(40)
      expect(document.activeElement?.getAttribute('aria-label')).toBe('Ask Demido')
    }
    const talk = wins().find((w) => w.view?.kind === 'demido')!
    act(() => focus(wins().find((w) => w.id !== talk.id)!.id))
  })

  it('says it plainly, once, when the system refuses the key just chosen', async () => {
    await desktop()
    tells({ state: 'refused', key: 'Ctrl+Alt+J', why: 'another program has it', by_hand: true })
    expect(toasts()).toEqual(['Your system did not give Demido the key Ctrl + Alt + J: another program has it. Another one may work.'])
    // As the app starts the next time: it stands in Settings, and is no news.
    tells({ state: 'refused', key: 'Ctrl+Alt+J', why: 'another program has it', by_hand: false })
    expect(toasts().length).toBe(1)
    expect(useAskKey.getState().at?.state).toBe('refused')
  })
})
