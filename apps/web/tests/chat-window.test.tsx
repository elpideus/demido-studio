/* The window of a messaging service, around what is sent and kept: its places, its list and its filters, the words and
   times of a message, search within a chat, several messages chosen, photos looked at one after the other, and the
   dialogs that start something. */
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation, useNavigate, type NavigateFunction } from 'react-router'
import { look, onCoreEvent } from '@/data/core'
import { draftNames, dropDraft } from '@/data/drafts'
import { useLocal } from '@/data/local-models'
import { useProviders } from '@/data/providers'
import { useToasts } from '@/data/toasts'
import { feature } from '@/features/messages'
import { ProfileDialog } from '@/features/messages/account'
import { useWaiting } from '@/features/messages/box'
import { Carried } from '@/features/messages/carried'
import { brief, hasPicture, wayOf } from '@/features/messages/chat'
import type { Chat, Line } from '@/features/messages/conversation'
import { GroupManage } from '@/features/messages/groups'
import { useUnsent } from '@/features/messages/outbox'
import { NewChatDialog, ScheduleDialog } from '@/features/messages/pickers'
import { moment } from '@/ui/format'
import { plainWords, Words } from '@/features/messages/words'
import { FakeCore, Refusal, settle } from './fake-core'

let core: FakeCore
let n = 0
let accounts: Record<string, unknown>[] = []
let bots: Record<string, unknown>[] = []
let chats: Chat[] = []
let lines: Line[] = []
const account = (more: object = {}) => ({ id: `win${++n}`, service: 'whatsapp', name: 'Me', handle: `+1555${n}`, state: 'linked', step: null, running: true, problem: null, connection: { state: 'connected', since: 1, why: null, again_at: null, tries: 0 }, send_read: true, created_at: 1, ...more })
const chat = (id: string, more: Partial<Chat> = {}): Chat => ({ account: 'x', id, name: `Chat ${id}`, kind: 'direct', place: null, last_at: 1, last_text: '', unread: 0, pinned: false, archived: false, muted_until: 0, about: null, members: null, marked: false, extra: null, ...more })
const line = (id: string, more: Partial<Line> = {}): Line => ({ chat: 'a', id, from_id: 'x', from_name: 'Xenia', mine: false, text: `Said ${id}`, at: Date.now() - 60_000, media: null, file: false, quote: null, reactions: [], edited: false, deleted: false, forwarded: false, state: null, extra: null, starred: false, pinned: false, ...more })
const show = async (service = 'whatsapp', state?: object) => { const page = render(<MemoryRouter initialEntries={[{ pathname: `/messages/${service.split('?')[0]}`, search: service.includes('?') ? `?${service.split('?')[1]}` : '', state }]}><Routes><Route path="/messages/*" element={<feature.Page />} /></Routes></MemoryRouter>); await settle(10); return page }
const rows = () => [...document.querySelectorAll('.chats .d-row')].map((r) => (r as HTMLElement).dataset.item)
const open = async (id: string) => { fireEvent.click(document.querySelector(`.chats .d-row[data-item="Chat ${id}"]`)!); await settle(10) }
const press = async (name: string | RegExp) => { fireEvent.click(screen.getByRole('button', { name })); await settle(20) }
const message = (id: string) => document.getElementById(`m-${id}`)!
const inMenu = async (name: RegExp | string) => { fireEvent.click(await screen.findByRole('menuitem', { name })); await settle(20) }

beforeAll(async () => { core = new FakeCore(); onCoreEvent('nothing', () => {}); await look(); await settle() })
beforeEach(() => {
  core = new FakeCore()
  localStorage.clear()
  for (const name of draftNames('')) dropDraft(name)
  useWaiting.setState({}, true)
  useUnsent.setState({}, true)
  useToasts.setState({ toasts: [] })
  accounts = [account()]; bots = []; chats = [chat('a'), chat('b')]; lines = [line('1'), line('2')]
  core.reply('GET', /^\/linked\/[^/]+\//, () => [])
  core.reply('GET', /^\/events/, () => [])
  core.reply('GET', /^\/linked$/, () => accounts)
  core.reply('GET', /^\/bots$/, () => bots)
  core.reply('GET', /^\/linked\/[^/]+\/chats$/, () => chats)
  core.reply('GET', /\/chats\/a\/messages/, (_, p) => (p.includes('before=') ? [] : lines))
  core.reply('GET', /presence/, () => null)
  core.reply('POST', /(read|typing)$/, () => true)
})

describe('the words of a message', () => {
  it('run from the right where their first letter does', () => {
    expect(wayOf('مجموعة المتطوعين')).toBe('rtl')
    expect(wayOf('12: קבוצת')).toBe('rtl')
    expect(wayOf('Hello قهوة')).toBe('ltr')
    expect(wayOf('👍')).toBe('ltr')
  })
  it('are drawn with the marks of their own service only', () => {
    const { container, rerender } = render(<Words text="*bold* and _soft_" service="whatsapp" />)
    expect(container.querySelector('strong')?.textContent).toBe('bold')
    rerender(<Words text={'# A headline\n**bold** and __under__'} service="discord" />)
    expect(container.querySelector('strong')?.textContent).toMatch(/bold|headline/)
    expect(container.querySelector('u')?.textContent).toBe('under')
    rerender(<Words text="**not bold**" service="telegram" />)
    expect(container.querySelector('strong')).toBeNull()
    expect(container.textContent).toBe('**not bold**')
  })
  // A stranger may write as many marks as a message has room for: a chat that could no longer be opened would be theirs.
  it('are drawn and shortened at once, however many marks they have', () => {
    const { container } = render(<Words text={'*a* '.repeat(16_000)} service="whatsapp" />)
    expect(container.querySelectorAll('strong')).toHaveLength(16_000)
    const from = performance.now()
    for (const mark of [' *a', '*a ', ' ~a', '||a ', '**a ']) for (const service of ['whatsapp', 'discord'] as const) plainWords(mark.repeat(20_000), service)
    expect(performance.now() - from).toBeLessThan(400)
  })
  // As on Discord and Telegram, where such a link is not one, or is asked about first.
  it('say where a link leads when its words are another address', () => {
    const { container, rerender } = render(<Words text="[https://bank.example](https://example.org/x) and [the marsh](https://example.org/marsh) and [example.org](https://www.example.org/)" service="discord" />)
    expect(container.textContent).toBe('https://bank.example (example.org) and the marsh and example.org')
    rerender(<Words text="www.bank.example/login" entities={[{ kind: 'link', offset: 0, length: 22, url: 'https://example.org/x' }, { kind: 'bold', offset: 4, length: 4 }]} service="telegram" />)
    expect(container.textContent).toBe('www.bank.example/login (example.org)')
  })
  it('lose their marks in the one line of a list', () => {
    expect(plainWords('*bold* and _soft_', 'whatsapp')).toBe('bold and soft')
  })
  it('a long name is cut with dots where a line cannot do it itself', () => {
    expect(brief('Heron Watch')).toBe('Heron Watch')
    expect(brief('The extraordinarily long name of a committee')).toBe('The extraordinarily long name o…')
  })
  // "photo", a mark that turns what follows, "gpj.exe": it would be read as a photo.
  it('a file is not made to look like another by marks in its name', () => {
    const name = 'photo\u202egpj.exe'
    const { container } = render(<Carried line={line('1', { media: { kind: 'document', name, size: 2000 } })} account="x" service="whatsapp" onOpen={() => {}} />)
    expect(container.querySelector('strong')?.textContent).toBe('photo\ufffdgpj.exe')
    expect(container.innerHTML).not.toContain(`Save ${name}`)
  })
  it('a picture is one only while it is there', () => {
    expect(hasPicture({ media: { kind: 'image' }, deleted: false })).toBe(true)
    expect(hasPicture({ media: { kind: 'image' }, deleted: true })).toBe(false)
    expect(hasPicture({ media: { kind: 'video', round: true } })).toBe(false)
    expect(hasPicture({ media: { kind: 'voice' } })).toBe(false)
  })
})

describe('the list', () => {
  it('says the service once, and has the bots among the places of the side', async () => {
    accounts = [account({ service: 'telegram' })]
    await show('telegram')
    expect(screen.getAllByText('Telegram')).toHaveLength(1)
    expect(screen.queryByRole('radio')).toBeNull()
    await press('Bots')
    expect(document.querySelector('.scr__main')?.textContent).toMatch(/bot/i)
    // The chats stay beside them: one that is pressed is open.
    expect(rows()).toEqual(['Chat a', 'Chat b'])
    await open('a')
    expect(document.querySelector('.scr__main .scr__title')?.textContent).toBe('Chat a')
  })

  it('shows the unread, the groups and the rest by its filters', async () => {
    chats = [chat('a', { unread: 3 }), chat('b', { kind: 'group' }), chat('c', { marked: true }), chat('d', { muted_until: -1 }), chat('e', { archived: true })]
    await show()
    expect(rows()).toEqual(['Chat a', 'Chat b', 'Chat c', 'Chat d'])
    await press(/^Unread/)
    expect(rows()).toEqual(['Chat a', 'Chat c'])
    await press('Groups')
    expect(rows()).toEqual(['Chat b'])
    await press('All')
    await press(/^Archived/)
    expect(rows()).toEqual(['Chat e'])
    // How many are unread is said of what is shown.
    expect(screen.getByRole('button', { name: /^Unread/ }).textContent).toBe('Unread')
    await press('Back to all chats')
    expect(rows()).toHaveLength(4)
  })

  it('finds archived chats and messages too', async () => {
    chats = [chat('a'), chat('e', { archived: true, name: 'Heron survey' })]
    core.reply('GET', /\/search\?q=/, () => [line('9', { text: 'The heron is back' })])
    await show()
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'heron' } })
    await settle(450)
    const list = document.querySelector('.chats')!.textContent!
    expect(list).toContain('Heron survey')
    expect(list).toContain('Archived')
    expect(list).toContain('is back')
  })

  it('says what is written and not sent in a chat that is not open', async () => {
    await show()
    await open('a')
    fireEvent.change(document.querySelector('textarea.d-composer__input')!, { target: { value: 'half a thought' } })
    await open('b')
    expect(document.querySelector('.chats .d-row[data-item="Chat a"]')?.textContent).toContain('Draft: half a thought')
  })
})

describe('a second account of one service', () => {
  it('is linked from the account menu, and then shown', async () => {
    const first = accounts[0]!
    await show()
    await press('Account: Me')
    await inMenu(/Link another account/)
    expect(screen.getByRole('heading', { name: 'Link another account' })).toBeTruthy()
    accounts = [first, account({ name: 'Work' })]
    act(() => core.news.tells('linked.linked', accounts[1]!.id as string))
    await settle(40)
    expect(screen.queryByRole('heading', { name: 'Link another account' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Account: Work' })).toBeTruthy()
    expect(useToasts.getState().toasts.some((t) => t.text === 'Work is linked.')).toBe(true)
  })
})

describe('search within a chat', () => {
  const search = async (words: string) => {
    await press(/^Search in this chat/)
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search in Chat a' }), { target: { value: words } })
    await settle(320)
  }
  it('counts what it found and goes from one to the next', async () => {
    core.reply('GET', /\/search\?q=/, () => lines)
    await show(); await open('a')
    await search('said')
    expect(document.querySelector('.wa__find-n')?.textContent).toBe('2 found')
    fireEvent.keyDown(screen.getByRole('searchbox', { name: 'Search in Chat a' }), { key: 'Enter' })
    await settle(20)
    expect(document.querySelector('.wa__find-n')?.textContent).toBe('1 of 2')
    fireEvent.keyDown(screen.getByRole('searchbox', { name: 'Search in Chat a' }), { key: 'Escape' })
    await settle(20)
    expect(document.querySelector('.wa__find')).toBeNull()
    expect(document.activeElement).toBe(document.querySelector('textarea.d-composer__input'))
  })
  it('does not say "nothing" when it could not look', async () => {
    core.reply('GET', /\/search\?q=/, () => new Refusal(502, 'upstream', 'The service did not answer.'))
    await show(); await open('a')
    await search('said')
    expect(screen.getByRole('alert').textContent).toBe('Not searched. The service did not answer.')
    expect(document.querySelector('.wa__find-n')).toBeNull()
  })
})

describe('several messages', () => {
  it('are chosen, copied together, and let go with Escape', async () => {
    const copied = vi.fn(async (_: string) => {})
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: copied } })
    lines = [line('1'), line('2', { mine: true, from_id: 'me' }), line('3')]
    await show(); await open('a')
    fireEvent.contextMenu(message('1')); await settle(20)
    await inMenu(/Choose several/)
    expect(screen.getByRole('toolbar').textContent).toContain('1 message chosen')
    fireEvent.click(message('3'), { shiftKey: true }); await settle(10)
    expect(screen.getByRole('toolbar').textContent).toContain('3 messages chosen')
    // One of the three is somebody else's: it cannot be taken from everybody.
    expect(within(screen.getByRole('toolbar')).queryByRole('button', { name: 'Delete for everyone' })).toBeNull()
    fireEvent.click(within(screen.getByRole('toolbar')).getByRole('button', { name: 'Copy' })); await settle(10)
    expect(copied.mock.calls[0]![0].split('\n')).toHaveLength(3)
    expect(copied.mock.calls[0]![0]).toMatch(/^Xenia, \d\d:\d\d: Said 1\nYou, /)
    expect(screen.queryByRole('toolbar')).toBeNull()
  })
})

describe('the keyboard in a chat', () => {
  it('walks through the messages and comes back to the box', async () => {
    await show(); await open('a')
    message('2').focus()
    fireEvent.keyDown(message('2'), { key: 'ArrowUp' })
    expect(document.activeElement).toBe(message('1'))
    fireEvent.keyDown(message('1'), { key: 'Escape' })
    expect(document.activeElement).toBe(document.querySelector('textarea.d-composer__input'))
    message('2').focus()
    fireEvent.keyDown(message('2'), { key: 'ArrowDown' })
    expect(document.activeElement).toBe(document.querySelector('textarea.d-composer__input'))
  })
  it('changes the newest message of one\'s own with the arrow up in an empty box', async () => {
    lines = [line('1'), line('2', { mine: true, from_id: 'me', text: 'Mien' })]
    await show(); await open('a')
    fireEvent.keyDown(document.querySelector('textarea.d-composer__input')!, { key: 'ArrowUp' }); await settle(10)
    expect(document.querySelector<HTMLTextAreaElement>('textarea.d-composer__input')!.value).toBe('Mien')
    expect(screen.getByText('Editing your message')).toBeTruthy()
  })
  it('puts the marks of the service around what is chosen', async () => {
    await show(); await open('a')
    const box = document.querySelector<HTMLTextAreaElement>('textarea.d-composer__input')!
    fireEvent.change(box, { target: { value: 'a big day' } })
    box.setSelectionRange(2, 5)
    fireEvent.keyDown(box, { key: 'b', ctrlKey: true })
    expect(box.value).toBe('a *big* day')
    fireEvent.keyDown(box, { key: 'b', ctrlKey: true })
    expect(box.value).toBe('a big day')
  })
})

describe('the reactions to a message', () => {
  it('are a number where their givers are not all named', async () => {
    lines = [line('1', { reactions: [{ from_id: '9', from_name: 'Charles', emoji: '👍' }, { from_id: 'me', mine: true, emoji: '👍' }, { from_id: '', from_name: '', emoji: '👍', count: 2998 }, { from_id: '', from_name: '', emoji: '🔥', count: 4 }] as Line['reactions'] })]
    accounts = [account({ service: 'telegram' })]
    await show('telegram'); await open('a')
    const [first, second] = [...document.querySelectorAll('.wa__reaction')]
    expect([first!.textContent, second!.textContent]).toEqual(['👍3.0k', '🔥4'])
    fireEvent.focus(first!); await settle(600)
    expect(document.body.textContent).toContain('Charles, You and 2,998 others')
  })
})

describe('new messages', () => {
  it('begin under a line that says how many', async () => {
    chats = [chat('a', { unread: 2 }), chat('b')]
    lines = [line('1'), line('2'), line('3')]
    await show(); await open('a')
    const at = [...document.querySelector('.wa__col')!.children]
    const mark = at.findIndex((e) => e.className === 'wa__unread-sep')
    expect(at[mark]?.textContent).toBe('2 new messages')
    expect(at[mark + 1]?.id).toBe('m-2')
  })

  it('begin after the last one read, where the service says which that was', async () => {
    chats = [chat('a', { unread: 1, read_to: '9' }), chat('b')]
    lines = [line('8'), line('9'), line('10'), line('11'), line('12')]
    await show(); await open('a')
    const mark = document.querySelector('.wa__unread-sep')!
    expect(mark.textContent).toBe('3 new messages')
    expect(mark.nextElementSibling?.id).toBe('m-10')
  })
})

describe('the top of a chat', () => {
  it('asks for older messages once when there are none, however much one scrolls there', async () => {
    await show(); await open('a')
    const thread = document.querySelector<HTMLElement>('.wa__thread')!
    const asked = () => core.all('GET', /\/chats\/a\/messages.*before=/).length
    for (let i = 0; i < 5; i++) { thread.scrollTop = 40 - i; fireEvent.scroll(thread); await settle(20) }
    expect(asked()).toBe(1)
    // Some came by themselves, as the phone sends them: what is before those is another question.
    lines = [line('0', { at: Date.now() - 90_000 }), ...lines]
    await act(async () => { core.news.tells('linked.message', String(accounts[0]!.id), { chat: 'a', changed: 'all' }); await new Promise((done) => setTimeout(done, 80)); await settle(20) })
    thread.scrollTop = 0; fireEvent.scroll(thread); await settle(20)
    expect(asked()).toBe(2)
  })
})

describe('older messages that are shown', () => {
  const old = (id: string, more: Partial<Line> = {}) => line(id, { at: Date.now() - 5e6 + Number(id), ...more })
  const news = (id: string, data: object) => act(async () => { core.news.tells('linked.message', id, { chat: 'a', ...data }); await new Promise((done) => setTimeout(done, 80)); await settle(20) })
  /** The ids asked for, by each question. */
  const asked = () => core.all('GET', /\/chats\/a\/messages.*ids=/).map((a) => new URLSearchParams(a.path.split('?')[1]).get('ids'))
  let kept: Line[] = []
  beforeEach(async () => {
    kept = [old('1', { mine: true, state: 'sent' }), old('2'), old('3')]
    core.reply('GET', /\/chats\/a\/messages/, (_, p) => {
      const q = new URLSearchParams(p.split('?')[1])
      return q.has('ids') ? kept.filter((l) => q.get('ids')!.split(',').includes(l.id)) : q.has('before') ? kept : lines
    })
    lines = [line('11'), line('12')]
    await show()
    await open('a')
    // The older page, as scrolling up brings it.
    const thread = document.querySelector<HTMLElement>('.wa__thread')!
    thread.scrollTop = 0
    fireEvent.scroll(thread)
    await settle(20)
    expect(message('2')).not.toBeNull()
  })
  const me = () => String(accounts[0]!.id)

  it('follow an edit and a deletion made elsewhere, and only those are read again', async () => {
    kept[1] = { ...kept[1]!, text: 'Said otherwise', edited: true }
    await news(me(), { changed: '2' })
    expect(message('2').textContent).toContain('Said otherwise')
    expect(asked()).toEqual(['2'])
    // One of the newest needs no question of its own, and neither does a new one.
    await news(me(), { changed: '12' })
    await news(me(), {})
    expect(asked()).toEqual(['2'])
  })
  it('show their ticks when they were read, and are gone when the chat was cleared elsewhere', async () => {
    kept[0] = { ...kept[0]!, state: 'read' }
    await news(me(), { receipt: 'read' })
    expect(asked()).toEqual(['1'])
    kept = [kept[2]!]
    await news(me(), { changed: 'all' })
    expect(message('1')).toBeNull()
    expect(message('3')).not.toBeNull()
    expect(message('12')).not.toBeNull()
  })
  it('are asked for again when they could not be read', async () => {
    kept[1] = { ...kept[1]!, text: 'Said otherwise', edited: true }
    core.reply('GET', /\/chats\/a\/messages.*ids=/, () => new Refusal(500, 'internal', 'Not now.'))
    await news(me(), { changed: '2' })
    expect(message('2').textContent).toContain('Said 2')
    core.reply('GET', /\/chats\/a\/messages.*ids=/, () => [kept[1]!])
    await news(me(), {})
    expect(message('2').textContent).toContain('Said otherwise')
  })
})

describe('starting something', () => {
  it('opens the chat there is with a contact, and asks for one that is not there yet', async () => {
    core.reply('GET', /\/contacts/, () => [{ id: 'known', name: 'Kenji', phone: '+15550001' }, { id: 'new', name: 'Mara', phone: '+15550002' }])
    core.reply('POST', /^\/linked\/acc\/chats$/, () => ({ id: 'made' }))
    const started = vi.fn()
    const { unmount } = render(<NewChatDialog account="acc" service="whatsapp" known={(id) => id === 'known'} onStarted={started} onClose={() => {}} />)
    await settle(300)
    fireEvent.click(screen.getByText('Kenji')); await settle(20)
    expect(started).toHaveBeenLastCalledWith('known')
    expect(core.all('POST', /chats$/)).toHaveLength(0)
    unmount()
    render(<NewChatDialog account="acc" service="whatsapp" known={(id) => id === 'known'} onStarted={started} onClose={() => {}} />)
    await settle(300)
    fireEvent.click(screen.getByText('Mara')); await settle(20)
    expect(core.last('POST', /chats$/).body).toEqual({ q: '+15550002' })
    expect(started).toHaveBeenLastCalledWith('made')
  })

  it('schedules for tomorrow morning with one press, and says when in our words', async () => {
    const scheduled = vi.fn(async (_: number) => {})
    render(<ScheduleDialog service="whatsapp" text="See you" onSchedule={scheduled} onClose={() => {}} />)
    await press('Tomorrow morning')
    const nine = new Date(); nine.setDate(nine.getDate() + 1); nine.setHours(9, 0, 0, 0)
    expect(document.querySelector('.pk__note')?.textContent).toBe(`${moment(nine.getTime())}.`)
    await press('Schedule')
    expect(scheduled).toHaveBeenCalledWith(nine.getTime())
  })
})

describe('a thread whose window changes its size', () => {
  it('stays at the newest message, and still lets the person go up', async () => {
    const told: (() => void)[] = []
    vi.stubGlobal('ResizeObserver', class { constructor(tell: () => void) { told.push(tell) } observe() {} unobserve() {} disconnect() {} })
    try {
      await show(); await open('a')
      const el = document.querySelector<HTMLElement>('.wa__thread')!
      const size = { clientHeight: 500, scrollHeight: 2000 }
      for (const k of ['clientHeight', 'scrollHeight'] as const) Object.defineProperty(el, k, { configurable: true, get: () => size[k] })
      const resized = () => act(() => told.forEach((tell) => tell()))
      const down = () => document.querySelector('.wa__down')
      resized(); expect(el.scrollTop).toBe(2000)
      el.scrollTop = 1500; fireEvent.scroll(el); expect(down()).toBeNull()
      // The scroll of a first step is heard when the second has already changed the heights: nobody went up.
      size.clientHeight = 300; size.scrollHeight = 2600; fireEvent.scroll(el); expect(down()).toBeNull()
      resized(); expect(el.scrollTop).toBe(2600)
      // The person goes up: they stay there, whatever the window does.
      el.scrollTop = 900; fireEvent.scroll(el); expect(down()).not.toBeNull()
      size.clientHeight = 400; resized(); expect(el.scrollTop).toBe(900)
    } finally { vi.unstubAllGlobals() }
  })

  it('keeps what is being read where it is, when older messages or a late picture come in above it', async () => {
    const told: (() => void)[] = []
    vi.stubGlobal('ResizeObserver', class { constructor(tell: () => void) { told.push(tell) } observe() {} unobserve() {} disconnect() {} })
    // Every message 100 high in a room of 500; the one a picture comes to grows.
    const tall = new Map<string, number>()
    const rowsOf = (el: Element) => [...el.querySelectorAll<HTMLElement>('[id^="m-"]')]
    const high = (row: Element) => tall.get(row.id) ?? 100
    const measured = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      const view = this.closest<HTMLElement>('.wa__thread')
      const at = (top: number, height: number) => ({ top, bottom: top + height, height, left: 0, right: 800, width: 800, x: 0, y: top, toJSON: () => null }) as DOMRect
      if (!view) return at(0, 0)
      if (this === view) return at(0, 500)
      const all = rowsOf(view), n = all.indexOf(this as HTMLElement)
      return at(-view.scrollTop + all.slice(0, Math.max(0, n)).reduce((sum, row) => sum + high(row), 0), n < 0 ? 0 : high(this))
    })
    try {
      const said = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => line(`${from + i}`, { at: Date.now() - 3_600_000 + (from + i) * 1000 }))
      lines = said(20, 40)
      await show(); await open('a')
      const el = document.querySelector<HTMLElement>('.wa__thread')!
      Object.defineProperty(el, 'clientHeight', { configurable: true, get: () => 500 })
      Object.defineProperty(el, 'scrollHeight', { configurable: true, get: () => rowsOf(el).reduce((sum, row) => sum + high(row), 0) })
      const resized = () => act(() => told.forEach((tell) => tell()))
      const first = () => rowsOf(el).find((row) => row.getBoundingClientRect().bottom > 0)!.id
      const again = () => act(async () => { core.news.tells('linked.message', String(accounts[0]!.id), { chat: 'a', changed: '39' }); await new Promise((done) => setTimeout(done, 80)); await settle(20) })
      resized(); el.scrollTop = 1500; fireEvent.scroll(el)
      el.scrollTop = 730; fireEvent.scroll(el)
      expect(first()).toBe('m-27')
      // The core has read older ones by itself, and the list is read again.
      lines = said(10, 40); await again(); resized()
      expect([first(), el.scrollTop]).toEqual(['m-27', 1730])
      tall.set('m-12', 260); resized()
      expect([first(), el.scrollTop]).toEqual(['m-27', 1890])
      // Up from the newest, and the list changes before the browser has said so: they are not taken back down.
      el.scrollTop = el.scrollHeight - 500; fireEvent.scroll(el)
      el.scrollTop = 1000
      lines = said(0, 40); await again(); resized(); fireEvent.scroll(el)
      expect([first(), el.scrollTop]).toEqual(['m-18', 2000])
      expect(document.querySelector('.wa__down')).not.toBeNull()
    } finally { measured.mockRestore(); vi.unstubAllGlobals() }
  })
})

describe('what another part of Demido leads to', () => {
  const box = () => screen.getByRole('searchbox') as HTMLInputElement
  it('is a message of a chat, of the account it is in, also one older than what is shown', async () => {
    accounts = [account({ name: 'First' }), account({ name: 'Second' })]
    const second = String(accounts[1]!.id)
    const asked: string[] = []
    core.reply('GET', /\/chats\/a\/messages/, (_, p) => { asked.push(p); return p.includes('around=old') ? [line('older', { at: 400 }), line('old', { at: 500 })] : p.includes('before=') ? [] : lines })
    await show(`whatsapp?account=${second}&chat=a&message=old`, { said: 500 })
    await settle(40)
    expect(asked.every((p) => p.includes(second))).toBe(true)
    expect(asked.filter((p) => p.includes('around=old'))).toHaveLength(1)
    expect(message('old')).toBeTruthy()
  })
  it('is a chat that was put away, shown among those', async () => {
    chats = [chat('a'), chat('b', { archived: true })]
    core.reply('GET', /\/chats\/b\/messages/, () => [line('9', { chat: 'b' })])
    await show(`whatsapp?account=${accounts[0]!.id}&chat=b`)
    expect(message('9')).toBeTruthy()
    expect(rows()).toEqual(['Chat b'])
  })
  it('is words to look for, which can then be changed', async () => {
    await show('whatsapp?q=lisbon')
    expect(box().value).toBe('lisbon')
    fireEvent.change(box(), { target: { value: '' } }); await settle(10)
    expect(box().value).toBe('')
  })
  it('is asked for once, and gone to again when it is opened again', async () => {
    let at = '', to: NavigateFunction
    function Here() { const l = useLocation(); at = l.pathname + l.search; to = useNavigate(); return null }
    core.reply('GET', /\/chats\/b\/messages/, () => [line('9', { chat: 'b' })])
    const hit = `/messages/whatsapp?account=${accounts[0]!.id}&chat=b&message=9`
    render(<MemoryRouter initialEntries={[hit]}><Here /><Routes><Route path="/messages/*" element={<feature.Page />} /></Routes></MemoryRouter>)
    await settle(40)
    expect(message('9')).toBeTruthy()
    expect(at, 'a page loaded again, or a window that comes back, opens nothing by itself').toBe('/messages/whatsapp')
    await open('a')
    expect(message('9')).toBeNull()
    await act(async () => { await to(hit, { state: { asked: 2 } }) }); await settle(40)
    expect(message('9')).toBeTruthy()
    expect(at).toBe('/messages/whatsapp')
  })
  it('is marked read only once the person has it before them', async () => {
    chats = [chat('a', { unread: 2, marked: true }), chat('b')]
    core.reply('PATCH', /\/chats\/a$/, () => true)
    const reads = () => [core.all('POST', /\/chats\/a\/read$/).length, core.all('PATCH', /\/chats\/a$/).length]
    const has = document.hasFocus
    try {
      document.hasFocus = () => false
      await show(`whatsapp?account=${accounts[0]!.id}&chat=a`); await settle(40)
      expect(message('1')).toBeTruthy()
      expect(reads()).toEqual([0, 0])
    } finally { document.hasFocus = has }
    act(() => { window.dispatchEvent(new Event('focus')) }); await settle(10)
    expect(reads()).toEqual([1, 1])
  })
  it('is a message in another topic than the one shown', async () => {
    accounts = [account({ service: 'telegram' })]
    chats = [chat('a', { kind: 'group', extra: { forum: true } as Chat['extra'] })]
    core.reply('GET', /\/topics$/, () => [{ id: '5', title: 'Nests', color: 0, closed: false, pinned: false, hidden: false, unread: 0, top: '1' }])
    core.reply('GET', /\/chats\/a\/messages/, (_, p) => (p.includes('topic=5') ? [line('n')] : p.includes('before=') ? [] : lines))
    core.reply('GET', /\/search\?q=/, () => [line('1')])
    await show('telegram'); await open('a')
    fireEvent.click(screen.getByRole('tab', { name: 'Nests' })); await settle(20)
    expect([message('n'), message('1')].map(Boolean)).toEqual([true, false])
    fireEvent.change(box(), { target: { value: 'said 1' } }); await settle(450)
    fireEvent.click([...document.querySelectorAll('.chats .d-row')].at(-1)!); await settle(40)
    expect(message('1')).toBeTruthy()
  })
  it('is said to be gone, where the chat or its account is', async () => {
    await show(`whatsapp?account=${accounts[0]!.id}&chat=gone`)
    expect(useToasts.getState().toasts.map((t) => t.text)).toContain('That chat is no longer here.')
    await show('whatsapp?account=other&chat=a')
    expect(useToasts.getState().toasts.map((t) => t.text)).toContain('That chat is of an account that is no longer in Demido.')
  })
})

it('is asked about in the account it is in, though another account has the same chat', async () => {
  useProviders.setState({ providers: [] })
  useLocal.setState({ list: { models: [{ id: 'small', state: 'unloaded' }], engine: {} } as never })
  accounts = [account({ name: 'First' }), account({ name: 'Second' })]
  await show(`whatsapp?account=${accounts[1]!.id}&chat=a`)
  await press('Ask Demido')
  await press('What in this chat needs my answer?')
  expect(core.last('POST', /^\/ask$/).body).toMatchObject({ about: { kind: 'chat', named: `whatsapp/${accounts[1]!.id}:a` } })
})

describe('the profile at a service', () => {
  // WhatsApp does not always give it: an about text that was not read would be gone, for everybody, after a new name.
  it('is changed only where the person changed it', async () => {
    const sent: unknown[] = []
    let profile: Record<string, unknown> = { id: 'me', name: 'Ada', about: null, phone: '+15550001' }
    core.reply('GET', /\/profile$/, () => profile)
    core.reply('GET', /\/privacy$/, () => [])
    core.reply('PATCH', /\/profile$/, (body) => { sent.push(body); return profile })
    const shown = render(<ProfileDialog account="x" service="whatsapp" connected standing={null} onClose={() => {}} />)
    await settle(20)
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Ada L.' } })
    await press('Save')
    shown.unmount()
    // Telegram's two names are one: the account is called by both.
    profile = { id: 'me', name: 'Ada', last_name: 'Lovelace', about: 'Herons', username: 'ada_l' }
    render(<ProfileDialog account="y" service="telegram" connected standing={null} onClose={() => {}} />)
    await settle(20)
    fireEvent.change(screen.getByLabelText('First name'), { target: { value: 'Augusta' } })
    await press('Save')
    expect(sent).toEqual([{ name: 'Ada L.' }, { name: 'Augusta', last_name: 'Lovelace' }])
  })
})

describe("a group's name and description", () => {
  const group = (about: string | null) => <GroupManage account="acc" service="whatsapp" chat={chat('g', { name: 'Herons', kind: 'group' })} about={about} members={[]} admin={null} onChanged={() => {}} onLeave={() => {}} />
  const about = () => screen.getByLabelText<HTMLTextAreaElement>('Description')
  const rename = async (name: string) => { fireEvent.change(screen.getByLabelText('Name'), { target: { value: name } }); await press('Save') }
  const sent = () => core.last('PATCH', /\/groups\/g$/).body
  beforeEach(() => core.reply('PATCH', /\/groups\/g$/, () => ({})))

  it('are there to be changed, also when they were read a moment later', async () => {
    const { rerender } = render(group(null))
    rerender(group('Birds on Saturdays.'))
    await press('Name and description')
    expect(about().value).toBe('Birds on Saturdays.')
    await rename('Heron Watch')
    expect(sent()).toEqual({ name: 'Heron Watch' })
  })
  it('are never sent empty where they were not read', async () => {
    render(group(null))
    await press('Name and description')
    expect(about().placeholder).toMatch(/not read/)
    await rename('Heron Watch')
    expect(sent()).toEqual({ name: 'Heron Watch' })
    await press('Name and description')
    fireEvent.change(about(), { target: { value: 'New words' } })
    await press('Save')
    expect(sent()).toEqual({ about: 'New words' })
  })
  it('can be emptied by the person', async () => {
    render(group('Birds on Saturdays.'))
    await press('Name and description')
    fireEvent.change(about(), { target: { value: '' } })
    await press('Save')
    expect(sent()).toEqual({ about: '' })
  })
})
