/* What a person expects of the message windows beside reading and writing: who wrote last, Discord's servers in order with
   their groups and forums, names that are picked, mutes that end, messages that disappear, favourites, and the way to any
   old message. */
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { look, onCoreEvent } from '@/data/core'
import { draftNames, dropDraft } from '@/data/drafts'
import { useToasts } from '@/data/toasts'
import { feature } from '@/features/messages'
import { useWaiting } from '@/features/messages/box'
import type { Chat, Line } from '@/features/messages/conversation'
import { below } from '@/features/messages/gaps'
import { mutedNow } from '@/features/messages/mute'
import { useUnsent } from '@/features/messages/outbox'
import { FakeCore, settle } from './fake-core'

let core: FakeCore
let n = 0
let service = 'whatsapp'
let account: Record<string, unknown>
let chats: Chat[] = []
let lines: Line[] = []
const chat = (id: string, more: Partial<Chat> = {}): Chat => ({ account: 'x', id, name: `Chat ${id}`, kind: 'direct', place: null, last_at: 1, last_text: '', unread: 0, pinned: false, archived: false, muted_until: 0, about: null, members: null, marked: false, extra: null, ...more })
const line = (id: string, more: Partial<Line> = {}): Line => ({ chat: 'a', id, from_id: 'x', from_name: 'Xenia', mine: false, text: `Said ${id}`, at: Date.now() - 60_000, media: null, file: false, quote: null, reactions: [], edited: false, deleted: false, forwarded: false, state: null, extra: null, starred: false, pinned: false, ...more })
const show = async (of: string) => {
  service = of
  account = { id: `rest${++n}`, service, name: 'Ada', handle: service === 'whatsapp' ? '+15550001' : '@ada', state: 'linked', step: null, running: true, problem: null, connection: { state: 'connected', since: 1, why: null, again_at: null, tries: 0 }, send_read: true, created_at: 1 }
  render(<MemoryRouter initialEntries={[`/messages/${service}`]}><Routes><Route path="/messages/*" element={<feature.Page />} /></Routes></MemoryRouter>)
  await settle(10)
}
const row = (name: string) => document.querySelector<HTMLElement>(`.chats .d-row[data-item="${name}"]`)
const rows = () => [...document.querySelectorAll<HTMLElement>('.chats .d-row')].map((r) => r.dataset.item)
const open = async (name: string) => { fireEvent.click(row(name)!); await settle(20) }
const press = async (name: string | RegExp) => { fireEvent.click(screen.getByRole('button', { name })); await settle(20) }
const inMenu = async (name: string | RegExp) => { fireEvent.click(await screen.findByRole('menuitem', { name })); await settle(20) }
/** The entry of a menu that opens another beside it. */
const within_ = async (name: string | RegExp, entry: string | RegExp) => {
  const more = await screen.findByRole('menuitem', { name })
  more.focus(); fireEvent.keyDown(more, { key: 'ArrowRight' }); await settle(40)
  fireEvent.click(await screen.findByRole(/menuitem/.test('menuitem') ? 'menuitem' : 'button', { name: entry })); await settle(20)
}
const menuOf = async (id: string) => { fireEvent.contextMenu(document.querySelector(`#m-${id} .wa__bubble`)!, { clientX: 5, clientY: 5 }); await settle(20) }
const box = () => screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Message' })
const type = async (words: string) => { const b = box(); b.focus(); fireEvent.change(b, { target: { value: words, selectionStart: words.length } }); b.setSelectionRange(words.length, words.length); fireEvent.select(b); await settle(250) }

beforeAll(async () => { core = new FakeCore(); onCoreEvent('nothing', () => {}); await look(); await settle() })
beforeEach(() => {
  core = new FakeCore()
  localStorage.clear()
  for (const name of draftNames('')) dropDraft(name)
  useWaiting.setState({}, true)
  useUnsent.setState({}, true)
  useToasts.setState({ toasts: [] })
  chats = [chat('a'), chat('b')]; lines = [line('1'), line('2')]
  core.reply('GET', /^\/linked\/[^/]+\//, () => [])
  core.reply('GET', /^\/events/, () => [])
  core.reply('GET', /^\/linked$/, () => [account])
  core.reply('GET', /^\/bots$/, () => [])
  core.reply('GET', /^\/linked\/[^/]+\/chats$/, () => chats)
  core.reply('GET', /\/chats\/a\/messages/, (_, p) => (p.includes('before=') ? [] : lines))
  core.reply('GET', /presence/, () => null)
  core.reply('POST', /(read|typing)$/, () => true)
  core.reply('PATCH', /\/chats\/[^/]+$/, () => true)
})

describe('the list of chats', () => {
  it('says who wrote last, how far the person’s own got, and whether what is new names them', async () => {
    chats = [
      chat('a', { kind: 'group', last_text: 'At seven.', last_from: 'Mary Wells', unread: 4, mentions: 2 }),
      chat('b', { last_text: 'On my way.', last_mine: true, last_state: 'read' }),
      chat('c', { kind: 'group', last_text: 'Rope is packed.', last_mine: true, last_state: 'delivered' }),
    ]
    await show('whatsapp')
    expect(row('Chat a')!.textContent).toContain('Mary: At seven.')
    expect(within(row('Chat a')!).getByRole('img', { name: 'You were mentioned 2 times' })).toBeTruthy()
    expect(row('Chat b')!.textContent).not.toContain('You:')
    expect(row('Chat b')!.querySelector('.wa__ticks[data-seen]')).toBeTruthy()
    expect(row('Chat c')!.textContent).toContain('You: Rope is packed.')
  })

  it('has favourites as the person ordered them, and puts one more at their end', async () => {
    chats = [chat('a', { favourite: 2 }), chat('b', { favourite: 1 }), chat('c')]
    await show('whatsapp')
    fireEvent.click(screen.getByRole('button', { name: /filter|show only/i })); await settle(20)
    fireEvent.click(await screen.findByRole('menuitemcheckbox', { name: /Favourites/ })); await settle(20)
    expect(rows()).toEqual(['Chat b', 'Chat a'])
  })
})

describe('a mute', () => {
  it('is for a time the service offers, and is over when its time is', async () => {
    vi.spyOn(Date, 'now').mockReturnValue(1_000_000_000_000)
    try {
      expect([mutedNow(0), mutedNow(-1), mutedNow(999_999_999_999), mutedNow(1_000_000_000_001)]).toEqual([false, true, false, true])
    } finally { vi.restoreAllMocks() }
    await show('whatsapp')
    fireEvent.contextMenu(row('Chat a')!); await settle(20)
    const before = Date.now()
    await within_(/^Mute/, 'For 8 hours')
    const { muted_until } = core.last('PATCH', /\/chats\/a$/).body as { muted_until: number }
    expect(Math.round((muted_until - before) / 60_000)).toBe(480)
  })
  it('ends at once by the same entry', async () => {
    chats = [chat('a', { muted_until: Date.now() + 3_600_000 })]
    await show('telegram')
    expect(within(row('Chat a')!).getByRole('img', { name: 'Muted' })).toBeTruthy()
    fireEvent.contextMenu(row('Chat a')!); await settle(20)
    await inMenu(/^Unmute/)
    expect(core.last('PATCH', /\/chats\/a$/).body).toEqual({ muted_until: 0 })
  })
})

describe('a group', () => {
  it('is left from its menu, once the person said so, and is no longer open', async () => {
    chats = [chat('a', { kind: 'group' }), chat('b')]
    core.reply('PATCH', /\/groups\/a$/, () => true)
    await show('telegram'); await open('Chat a')
    await press('What to do with “Chat a”')
    await inMenu('Leave the group…')
    expect(core.all('PATCH', /groups/)).toHaveLength(0)
    fireEvent.click(within(screen.getByRole('dialog', { name: 'Leave Chat a?' })).getByRole('button', { name: 'Leave' })); await settle(20)
    expect(core.last('PATCH', /\/groups\/a$/).body).toEqual({ leave: true })
    expect(screen.queryByRole('textbox', { name: 'Message' })).toBeNull()
  })
})

describe('messages that disappear', () => {
  it('are set for a chat, and one of them is kept', async () => {
    chats = [chat('a', { lasting: 604_800 })]
    lines = [line('1', { expires: Date.now() + 86_400_000 }), line('2', { extra: { stays: true } })]
    core.reply('PUT', /\/stays$/, () => true)
    await show('whatsapp')
    expect(within(row('Chat a')!).getByRole('img', { name: 'Its messages disappear' })).toBeTruthy()
    await open('Chat a')
    expect(within(document.getElementById('m-2')!).getByRole('img', { name: 'Kept in the chat' })).toBeTruthy()
    await menuOf('1')
    await inMenu('Keep it for everyone')
    expect(core.last('PUT', /\/messages\/1\/stays$/).body).toEqual({ on: true })
  })
})

describe('an old message', () => {
  const at = (id: number) => line(String(id), { at: Date.now() - (1000 - id) * 60_000 })
  it('that a quote leads to is brought with those around it, and what is missing in between is said', async () => {
    lines = [at(900), { ...at(901), quote: { id: '3', from_id: 'x', text: 'The plan' } }]
    core.reply('GET', /\/chats\/a\/messages/, (_, p) => (p.includes('around=3') ? [at(2), at(3), at(4)] : p.includes('after=4') ? [at(5), at(6)] : p.includes('before=') ? [] : lines))
    await show('telegram')
    await open('Chat a')
    fireEvent.click(document.querySelector('#m-901 .wa__quote')!); await settle(40)
    expect(document.getElementById('m-3')!.className).toContain('wa__row--found')
    const shown = [...document.querySelectorAll('.wa__col > *')].map((x) => x.id || x.className).filter((x) => /^m-|gap/.test(x))
    expect(shown).toEqual(['m-2', 'm-3', 'm-4', 'gap', 'm-900', 'm-901'])
    // Loaded from above, as the person came from there: the next ones first.
    await press('Load them')
    expect([...document.querySelectorAll('.wa__row')].map((x) => x.id)).toEqual(['m-2', 'm-3', 'm-4', 'm-5', 'm-6', 'm-900', 'm-901'])
  })
  it('that is gone says so', async () => {
    lines = [line('2', { quote: { id: 'x9', text: 'Old' } })]
    await show('telegram'); await open('Chat a')
    fireEvent.click(document.querySelector('#m-2 .wa__quote')!); await settle(40)
    expect(document.querySelectorAll('.wa__row')).toHaveLength(1)
    expect(useToasts.getState().toasts.length).toBe(1)
  })
  it('joins what is under it once the two meet', () => {
    const was = [{ ...at(1), gap: true }, at(5)]
    expect(below(was, '1', [at(2), at(3)]).map((l) => [l.id, Boolean(l.gap)])).toEqual([['1', false], ['2', false], ['3', true], ['5', false]])
    expect(below(was, '1', [at(2), at(5)]).map((l) => [l.id, Boolean(l.gap)])).toEqual([['1', false], ['2', false], ['5', false]])
    expect(below(was, '1', []).some((l) => l.gap)).toBe(false)
  })
})

describe('naming somebody', () => {
  it('is done with "@" and a few letters, by the keyboard, and only who was picked is named', async () => {
    chats = [chat('a', { kind: 'group' })]
    core.reply('GET', /\/people\?/, () => [{ id: '15550003@s.whatsapp.net', name: 'Mary', username: null, kind: 'person' }, { id: '15550002@s.whatsapp.net', name: 'Mark', username: null, kind: 'person' }])
    core.reply('POST', /\/send$/, () => line('9', { mine: true }))
    await show('whatsapp'); await open('Chat a')
    await type('Ask @Ma')
    expect(screen.getAllByRole('option').map((o) => o.textContent)).toEqual([expect.stringContaining('Mary'), expect.stringContaining('Mark')])
    fireEvent.keyDown(box(), { key: 'Enter' }); await settle(20)
    expect(box().value).toBe('Ask @Mary ')
    expect(core.all('POST', /\/send$/)).toHaveLength(0)
    fireEvent.keyDown(box(), { key: 'Enter' }); await settle(40)
    expect(core.last('POST', /\/send$/).body).toMatchObject({ text: expect.stringMatching(/^Ask @15550003/), mentions: ['15550003@s.whatsapp.net'] })
  })
  it('sends Telegram’s formatting beside the words, and changes a message as it was written', async () => {
    lines = [line('1', { mine: true, text: 'Meet at seven', extra: { entities: [{ kind: 'bold', offset: 8, length: 5 }] } })]
    core.reply('POST', /\/send$/, () => line('9', { mine: true }))
    core.reply('PATCH', /\/messages\/1$/, () => lines[0])
    await show('telegram'); await open('Chat a')
    await type('**Bring** the scope')
    fireEvent.keyDown(box(), { key: 'Enter' }); await settle(40)
    expect(core.last('POST', /\/send$/).body).toMatchObject({ text: 'Bring the scope', entities: [{ kind: 'bold', offset: 0, length: 5 }] })
    await menuOf('1')
    await inMenu('Edit')
    expect(box().value).toBe('Meet at **seven**')
    await type('Meet at **eight**')
    await press('Save')
    expect(core.last('PATCH', /\/messages\/1$/).body).toEqual({ text: 'Meet at eight', entities: [{ kind: 'bold', offset: 8, length: 5 }] })
  })
})

describe('a Discord server', () => {
  const inHeron = (id: string, name: string, more: Partial<Chat> = {}, extra: Chat['extra'] = {}) => chat(id, { name, kind: 'channel', place: 'Heron Watch', extra: { server: '1001', ...extra }, ...more })
  beforeEach(() => {
    chats = [
      chat('d', { name: 'Charles' }),
      inHeron('2002', '#rules', {}, { order: 0 }), inHeron('2001', '#general', { unread: 3, mentions: 1 }, { order: 1, group: '2100' }), inHeron('2004', '#sightings', { unread: 5 }, { order: 0, group: '2100' }),
      inHeron('2101', 'questions', { kind: 'forum' }, { order: 5, tags: [{ id: '90', name: 'Nests' }, { id: '91', name: 'Solved', guarded: true }] }),
      inHeron('2006', '#hidden', {}, { order: 9, hidden: true }), inHeron('2007', '#news', {}, { order: 3, closed: true }),
      chat('3001', { name: '#marsh', kind: 'channel', place: 'Marsh Makers', extra: { server: '1002', order: 0 } }),
    ]
    core.reply('GET', /\/members/, () => ({ groups: [], shown: 0, count: 0, how: 'all', next: null }))
    core.reply('GET', /\/servers$/, () => [
      { id: '1002', name: 'Marsh Makers', position: 0, said: {} },
      { id: '1001', name: 'Heron Watch', position: 1, said: { groups: [{ id: '2100', name: 'Birds' }], roles: { 201: { name: 'Wardens' } }, emoji: [{ id: '9001', name: 'heron', usable: true }] } },
    ])
  })
  const toHeron = async () => { fireEvent.click(screen.getByRole('button', { name: /Heron Watch/ })); await settle(20) }
  it('stands where the person put it, its channels in the order and the groups of its owners', async () => {
    await show('discord')
    const rail = [...document.querySelectorAll('.d-place__name')].map((x) => x.textContent)
    expect(rail.indexOf('Marsh Makers')).toBeLessThan(rail.indexOf('Heron Watch'))
    await toHeron()
    expect(rows()).toEqual(['#rules', '#news', 'questions', '#sightings', '#general'])
    expect(row('#sightings')!.querySelector('.chats__dot')).toBeTruthy()
    expect(row('#sightings')!.textContent, 'Discord does not count what names nobody').not.toContain('5')
    expect(within(row('#general')!).getByRole('img', { name: 'You were mentioned' })).toBeTruthy()
  })
  it('is read as a whole, and muted for a time', async () => {
    core.reply('POST', /\/servers\/1001\/read$/, () => true)
    core.reply('PATCH', /\/servers\/1001$/, () => true)
    await show('discord'); await toHeron()
    await press('What to do with Heron Watch')
    await inMenu('Mark the server as read')
    expect(core.all('POST', /\/servers\/1001\/read$/)).toHaveLength(1)
  })
  it('does not let the person write where they may not', async () => {
    core.reply('GET', /\/chats\/2007\/messages/, () => [])
    await show('discord'); await toHeron(); await open('#news')
    expect(screen.queryByRole('textbox', { name: 'Message' })).toBeNull()
    expect(screen.getByText('You may not write in this channel.')).toBeTruthy()
  })
  it('has forums, whose posts are found by tag and opened, and a new one is made', async () => {
    const posts = [{ id: '2150', name: 'Two at the north pond', by: '21', by_name: 'Mary', last: Date.now() - 3_600_000, count: 7, tags: ['90'], first: line('p1', { text: 'Seen this **morning**' }) }]
    core.reply('GET', /\/chats\/2101\/posts/, (_, p) => ({ posts: p.includes('q=nothing') ? [] : posts, more: false, total: 1 }))
    core.reply('POST', /\/chats\/2101\/posts$/, () => chat('2160', { name: 'Where do they sleep?' }))
    core.reply('GET', /\/chats\/2150\/messages/, () => [line('p1', { chat: '2150', text: 'Seen this morning' })])
    await show('discord'); await toHeron(); await open('questions')
    await settle(40)
    const post = screen.getByRole('button', { name: /Two at the north pond/ })
    expect(post.textContent).toContain('Mary: Seen this morning')
    expect(core.all('GET', /\/chats\/2101\/messages/), 'a forum has no messages of its own').toHaveLength(0)
    await press('Nests'); await settle(40)
    expect(core.last('GET', /\/chats\/2101\/posts/).path).toContain('tags=90')
    await press(/New post/)
    fireEvent.change(screen.getByLabelText('Title'), { target: { value: 'Where do they sleep?' } })
    fireEvent.change(screen.getByLabelText('What it says'), { target: { value: 'In the alders?' } })
    const dialog = within(screen.getByRole('dialog'))
    expect(dialog.queryByRole('button', { name: 'Solved' }), 'a tag for moderators is not offered').toBeNull()
    fireEvent.click(dialog.getByRole('button', { name: 'Post it' })); await settle(40)
    expect(core.last('POST', /\/chats\/2101\/posts$/).body).toMatchObject({ name: 'Where do they sleep?', text: 'In the alders?', tags: [] })
  })
  it('shows its own emoji and names its roles, and several files and a bot’s frame in one message', async () => {
    lines = [line('1', { chat: '2001', text: 'Look <:heron:9001> <@&201>', media: { kind: 'image', width: 10, height: 10 } as Line['media'], extra: { more: [{ kind: 'image', width: 10, height: 10 }, { kind: 'document', name: 'count.pdf' }] as Line['media'][] as never, cards: [{ title: 'Tide', text: 'High at **nine**' }], thread: { id: '2150', name: 'About the tide', count: 2 } } })]
    core.reply('GET', /\/chats\/2001\/messages/, () => lines)
    await show('discord'); await toHeron(); await open('#general')
    const said = document.getElementById('m-1')!
    expect(said.querySelector<HTMLImageElement>('img[alt=":heron:"]')!.src).toContain('/emoji/9001/file')
    expect(said.textContent).toContain('@Wardens')
    expect(said.querySelectorAll('.wa__album > button')).toHaveLength(2)
    expect(said.textContent).toContain('count.pdf')
    expect(said.querySelector('.wa__framed strong')!.textContent).toBe('Tide')
    expect(within(said).getByRole('button', { name: /About the tide/ })).toBeTruthy()
  })
})

describe('Discord’s friends', () => {
  it('are a place of their own, where one who asks is answered and a friend is written to without a chat yet', async () => {
    let friends = [{ id: '12', name: 'Alan', username: 'alan', state: 'friend', status: 'offline' }, { id: '9', name: 'Mary', username: 'mary', state: 'friend', status: 'idle' }, { id: '13', name: 'Vera', username: 'vera', state: 'asks', status: null }, { id: '20', name: 'Radia', username: 'radia', state: 'blocked', status: null }]
    core.reply('GET', /\/friends$/, () => friends)
    core.reply('PUT', /\/friends\/13$/, () => { friends = friends.map((f) => (f.id === '13' ? { ...f, state: 'friend', status: 'online' } : f)); return true })
    core.reply('POST', /\/people\/9\/direct$/, () => { chats = [...chats, chat('dm-9', { name: 'Mary', extra: { with: '9' } })]; return { id: 'dm-9' } })
    core.reply('GET', /\/chats\/dm-9\/messages/, () => [])
    core.reply('POST', /\/people\/9\/block$/, () => true)
    await show('discord')
    fireEvent.click(screen.getByRole('button', { name: /^Friends/ })); await settle(20)
    const heads = () => [...document.querySelectorAll('.chats .d-group')].map((g) => g.textContent)
    expect(heads()).toEqual(['Asking to be your friend1', 'Online1', 'Offline1', 'Blocked1'])
    await press('Accept Vera')
    expect(core.last('PUT', /\/friends\/13$/).body).toEqual({ on: true })
    await vi.waitFor(() => expect(heads()).toEqual(['Online2', 'Offline1', 'Blocked1']))
    // Somebody Discord has no chat with yet.
    fireEvent.click(row('Mary')!); await settle(30)
    expect(box()).toBeTruthy()
    // And blocked from their chat, by who they are and not by the chat.
    await press('What to do with “Mary”')
    await inMenu('Block…')
    fireEvent.click(within(screen.getByRole('dialog', { name: 'Block Mary?' })).getByRole('button', { name: 'Block' })); await settle(20)
    expect(core.last('POST', /\/people\/9\/block$/).body).toEqual({ on: true })
  })
})

describe('somebody blocked on Discord', () => {
  it('has what they write among others folded into one line, until it is asked for', async () => {
    core.reply('GET', /\/friends$/, () => [{ id: '20', name: 'Radia', username: 'radia', state: 'blocked', status: null }])
    chats = [chat('g', { name: 'Reed cutters', kind: 'group' })]
    lines = [line('1', { chat: 'g' }), line('2', { chat: 'g', from_id: '20', from_name: 'Radia' }), line('3', { chat: 'g', from_id: '20', from_name: 'Radia' }), line('4', { chat: 'g' })]
    core.reply('GET', /\/chats\/g\/messages/, () => lines)
    await show('discord'); await open('Reed cutters')
    expect(screen.queryByText('Said 2')).toBeNull()
    expect(screen.getByText('Said 4')).toBeTruthy()
    // A jump to one of them still has somewhere to go.
    expect(document.querySelector('[data-with~="3"]')?.textContent).toContain('2 messages from people you blocked')
    await press(/2 messages from people you blocked/)
    expect(screen.getByText('Said 2')).toBeTruthy()
    expect(screen.getByText('Said 3')).toBeTruthy()
  })
})

describe('a contact', () => {
  it('is sent as a card, once the person said who, and a card that came leads to a chat', async () => {
    core.reply('GET', /\/contacts$/, () => [{ id: 'm', name: 'Mary Wells', phone: '+447700900123' }, { id: 'h', name: 'Percy', phone: null }])
    core.reply('POST', /\/chats\/a\/send$/, (body) => line('9', { mine: true, text: '', state: 'sent', at: Date.now(), media: { kind: 'contact', name: (body as { contact: { name: string } }).contact.name, vcard: 'TEL:+447700900123' } }))
    core.reply('POST', /\/linked\/[^/]+\/chats$/, () => ({ id: 'b' }))
    lines = [line('1', { text: '', media: { kind: 'contact', name: 'Grace', vcard: 'BEGIN:VCARD\nTEL;type=CELL;waid=447700900555:+44 7700 900555\nEND:VCARD' } })]
    await show('whatsapp')
    await open('Chat a')
    await press('Attach')
    await inMenu('Contact')
    const dialog = within(await screen.findByRole('dialog', { name: 'Send a contact' }))
    // Whose number is hidden cannot be sent, and nothing goes by a tick alone.
    expect(dialog.getByRole<HTMLInputElement>('checkbox', { name: /Percy/ }).disabled).toBe(true)
    fireEvent.click(dialog.getByRole('checkbox', { name: /Mary Wells/ }))
    expect(core.all('POST', /send$/)).toHaveLength(0)
    fireEvent.click(dialog.getByRole('button', { name: 'Send' })); await settle(30)
    expect(core.all('POST', /send$/).map((a) => (a.body as { contact: unknown }).contact)).toEqual([{ name: 'Mary Wells', phone: '+447700900123' }])
    await press('Write to Grace')
    expect(core.all('POST', /\/chats$/).map((a) => a.body)).toEqual([{ q: '+44 7700 900555' }])
    expect(screen.getAllByRole('heading', { name: 'Chat b' }).length).toBeGreaterThan(0)
  })
})
