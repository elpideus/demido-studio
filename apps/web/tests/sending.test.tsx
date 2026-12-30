/* A message on its way: in its chat at once, sent once however often it is tried, and never lost: neither when it does
   not go, nor when the chat is left or the window closed. */
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { MessageCircle } from 'lucide-react'
import { look, onCoreEvent } from '@/data/core'
import { draftNames, draftOf, dropDraft } from '@/data/drafts'
import { useToasts } from '@/data/toasts'
import { changeWaiting, useWaiting } from '@/features/messages/box'
import { Comments } from '@/features/messages/comments'
import { Chats, type Chat, type Line } from '@/features/messages/conversation'
import { fileOf } from '@/features/messages/kept-files'
import type { LinkedAccount } from '@/features/messages/linked'
import { begin, FRESH_MS, moveTo, useUnsent, type Unsent } from '@/features/messages/outbox'
import { StoryComposer, StoryViewer } from '@/features/messages/stories'
import { BREAKS, FakeCore, LATER, Refusal, settle } from './fake-core'

let core: FakeCore
const account = { id: 'acc', service: 'whatsapp', name: 'Me', handle: '+1', state: 'linked', step: null, running: true, problem: null, connection: { state: 'connected', since: 1, why: null, again_at: null, tries: 0 }, send_read: true, created_at: 1 } as LinkedAccount
const chat = (id: string): Chat => ({ account: 'acc', id, name: `Chat ${id}`, kind: 'direct', place: null, last_at: 1, last_text: '', unread: 0, pinned: false, archived: false, muted_until: 0, about: null, members: null, marked: false, extra: null })
const line = (chatId: string, id: string, text: string, at = 1, more: Partial<Line> = {}): Line => ({ chat: chatId, id, from_id: 'x', from_name: 'X', mine: false, text, at, media: null, file: false, quote: null, reactions: [], edited: false, deleted: false, forwarded: false, state: null, extra: null, starred: false, pinned: false, ...more })
const mine = (chatId: string, id: string, text: string, more: Partial<Line> = {}) => line(chatId, id, text, Date.now(), { mine: true, state: 'sent', ...more })
const lines: Record<string, Line[]> = {}
const path = (what: string) => new RegExp(`^/linked/acc/chats/${what}`)

const show = (more: object = {}) => render(<MemoryRouter><Chats account={{ ...account, ...more }} svc={{ id: 'whatsapp', name: 'WhatsApp', icon: MessageCircle } as never} onRemove={() => {}} /></MemoryRouter>)
const open = async (name: string) => { fireEvent.click(document.querySelector('.scr__side')!.querySelector(`[data-item="${name}"]`) ?? screen.getAllByText(name)[0]); await settle(5) }
const box = () => document.querySelector<HTMLTextAreaElement>('textarea.d-composer__input')!
const write = async (text: string) => { fireEvent.change(box(), { target: { value: text } }); fireEvent.keyDown(box(), { key: 'Enter' }); await settle() }
const sends = (id: string) => core.all('POST', path(`${id}/send$`))
const key = (asked: { body: unknown }) => (asked.body as { key: string }).key
/** The bubbles in the open chat with these words, whichever kind they are. */
const bubbles = (text: string) => [...document.querySelectorAll('.wa__thread .wa__text')].filter((x) => x.textContent === text)
const press = async (name: string | RegExp) => { fireEvent.click(screen.getByRole('button', { name })); await settle(5) }
const tells = async (kind: string, data: Record<string, unknown>) => { act(() => core.news.tells(kind, 'acc', data)); await settle(60) }
const stands = (state: string) => tells('linked.connection', { state, since: 1, why: null, again_at: null, tries: 0 })
/** The page is read again: what is in memory is gone, and what this browser keeps is not. */
const reload = async (left: ReturnType<typeof render>) => { left.unmount(); act(() => useUnsent.setState({}, true)); act(() => begin()); await settle() }

beforeAll(async () => { core = new FakeCore(); onCoreEvent('nothing', () => {}); await look(); await settle() })
beforeEach(() => {
  core = new FakeCore()
  for (const name of draftNames('')) dropDraft(name)
  useWaiting.setState({}, true)
  useUnsent.setState({}, true)
  useToasts.setState({ toasts: [] })
  for (const id of ['a', 'b']) lines[id] = [line(id, `${id}1`, `Said in ${id}`)]
  core.reply('GET', /^\/linked\/acc\//, () => [])
  core.reply('GET', /^\/events/, () => [])
  core.reply('GET', /^\/linked\/acc\/chats$/, () => [chat('a'), chat('b')])
  core.reply('GET', path('[ab]/messages'), (_, p) => lines[p.split('/')[4]])
  core.reply('GET', /presence/, () => null)
  core.reply('POST', path('[ab]/(read|typing)'), () => true)
  URL.createObjectURL = () => 'blob:here'
  URL.revokeObjectURL = () => {}
})

// What was still being asked ends: the next test's messages do not wait for it.
afterEach(async () => { act(() => useUnsent.setState({}, true)); for (const asked of core.all('POST', /./)) await asked.breaks() })

describe('a message that is sent', () => {
  it('is in its chat at once, and one bubble when it is there', async () => {
    core.reply('POST', path('a/send$'), () => LATER)
    show(); await settle(5); await open('Chat a')
    await write('hello')
    expect(bubbles('hello')).toHaveLength(1)
    expect(within(document.querySelector('.uns') as HTMLElement).getByLabelText('Being sent')).toBeTruthy()
    const now = mine('a', 'n1', 'hello')
    lines.a = [...lines.a, now]
    await sends('a')[0].answer(now); await settle(60)
    expect(bubbles('hello')).toHaveLength(1)
    expect(screen.queryByLabelText('Being sent')).toBeNull()
    expect(Object.keys(localStorage).filter((k) => k.startsWith('demido.unsent.'))).toEqual([])
  })

  it('is one bubble when the message comes before the answer', async () => {
    core.reply('POST', path('a/send$'), () => LATER)
    show(); await settle(5); await open('Chat a')
    await write('hello')
    const now = mine('a', 'n1', 'hello')
    lines.a = [...lines.a, now]
    // First the service's own echo, that knows no key, then the core's news with it, then the answer.
    await tells('linked.message', { chat: 'a', mine: true })
    expect(bubbles('hello')).toHaveLength(1)
    await tells('linked.message', { chat: 'a', mine: true, id: 'n1', key: key(sends('a')[0]) })
    expect(bubbles('hello')).toHaveLength(1)
    await sends('a')[0].answer(now); await settle(60)
    expect(bubbles('hello')).toHaveLength(1)
    expect(sends('a')).toHaveLength(1)
  })

  it('stays its own bubble when the same words were said before', async () => {
    core.reply('POST', path('a/send$'), () => LATER)
    lines.a = [...lines.a, mine('a', 'old', 'ok')]
    show(); await settle(5); await open('Chat a')
    await write('ok')
    expect(bubbles('ok')).toHaveLength(2)
    await tells('linked.message', { chat: 'a', mine: false })
    expect(bubbles('ok')).toHaveLength(2)
  })
})

describe('a message that was not sent', () => {
  beforeEach(() => core.reply('POST', path('a/send$'), () => new Refusal(502, 'upstream', 'WhatsApp said no.')))

  it('says why, and is tried again with the same key', async () => {
    show(); await settle(5); await open('Chat a')
    await write('hello')
    expect(screen.getByText(/WhatsApp said no\./)).toBeTruthy()
    core.reply('POST', path('a/send$'), () => LATER)
    await press('Try again')
    expect(sends('a')).toHaveLength(2)
    expect(key(sends('a')[1])).toBe(key(sends('a')[0]))
    expect(sends('a')[1].body).toEqual(sends('a')[0].body)
    await write('hello')
    await sends('a')[1].answer(mine('a', 'n1', 'hello')); await settle(5)
    expect(key(sends('a')[2])).not.toBe(key(sends('a')[0]))
  })

  it('is still there after the chat was left, and after the page was read again', async () => {
    const page = show(); await settle(5); await open('Chat a')
    await write('hello')
    await open('Chat b')
    expect(bubbles('hello')).toHaveLength(0)
    expect(within(document.querySelector('.scr__side') as HTMLElement).getByLabelText('Not sent:')).toBeTruthy()
    const first = key(sends('a')[0])
    await reload(page)
    show(); await settle(5); await open('Chat a')
    expect(bubbles('hello')).toHaveLength(1)
    await press('Try again')
    expect(sends('a').map(key)).toEqual([first, first])
  })

  it('says it in a notice when another chat is open', async () => {
    core.reply('POST', path('a/send$'), () => LATER)
    show(); await settle(5); await open('Chat a')
    await write('hello')
    await open('Chat b')
    await sends('a')[0].answer({ error: { code: 'upstream', message: 'WhatsApp said no.' } }, 502); await settle(5)
    expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['Not sent to Chat a. WhatsApp said no.'])
    await open('Chat a')
    core.reply('POST', path('a/send$'), () => mine('a', 'n1', 'hello'))
    await press('Try again')
    expect(useToasts.getState().toasts.filter((t) => !t.leaving)).toEqual([])
  })

  it('goes back in the box to be changed, with what it answers, or is deleted', async () => {
    show(); await settle(5); await open('Chat a')
    await write('hello')
    fireEvent.change(box(), { target: { value: 'since' } })
    await press('Edit')
    expect(box().value).toBe('hello\n\nsince')
    expect(bubbles('hello')).toHaveLength(0)
    fireEvent.keyDown(box(), { key: 'Enter' }); await settle()
    await press('Delete')
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
    expect(Object.keys(localStorage).filter((k) => k.startsWith('demido.unsent.'))).toEqual([])
  })

  it('holds those written after it, which follow once it went', async () => {
    core.reply('POST', path('a/send$'), () => LATER)
    show(); await settle(5); await open('Chat a')
    await write('one'); await write('two')
    await sends('a')[0].answer({ error: { code: 'upstream', message: 'No.' } }, 502); await settle(5)
    expect(sends('a')).toHaveLength(1)
    expect(screen.getByText('Waits for the message before it.')).toBeTruthy()
    await press('Try again')
    await sends('a')[1].answer(mine('a', 'n1', 'one')); await settle(5)
    expect(sends('a').map((s) => (s.body as { text: string }).text)).toEqual(['one', 'one', 'two'])
  })

  it('goes by itself when the account is connected again, if it was just written', async () => {
    core.reply('POST', path('a/send$'), () => new Refusal(502, 'unreachable', 'WhatsApp is not connected now, so this was not done.'))
    show(); await settle(5); await open('Chat a')
    await write('hello')
    await stands('waiting')
    expect(sends('a')).toHaveLength(1)
    await stands('connected')
    expect(sends('a').map(key)).toEqual([key(sends('a')[0]), key(sends('a')[0])])
    const [it] = Object.values(useUnsent.getState())
    act(() => useUnsent.setState({ [it.key]: { ...it, asked: Date.now() - FRESH_MS - 1 } }))
    await stands('connected')
    expect(sends('a')).toHaveLength(2)
  })

  it('says what to unlock', async () => {
    core.reply('POST', path('a/send$'), () => new Refusal(423, 'keyring', 'x'))
    show(); await settle(5); await open('Chat a')
    await write('hello')
    expect(screen.getByText(/keyring is locked: unlock it/)).toBeTruthy()
    core.reply('POST', path('a/send$'), () => new Refusal(423, 'locked', 'x'))
    await press('Try again')
    expect(screen.getByText(/vault is locked: unlock it/)).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Unlock…' })).toBeTruthy()
  })
})

describe('several messages written while the account was not connected', () => {
  it('all go, in order, once it is', async () => {
    core.reply('POST', path('a/send$'), () => new Refusal(502, 'unreachable', 'Not connected.'))
    show(); await settle(5); await open('Chat a')
    await write('one'); await write('two'); await write('three')
    let n = 0
    core.reply('POST', path('a/send$'), (body) => mine('a', `n${++n}`, (body as { text: string }).text))
    await stands('connected')
    expect(sends('a').slice(3).map((s) => (s.body as { text: string }).text)).toEqual(['one', 'two', 'three'])
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
  })
})

describe('a message of which it is not known whether it arrived', () => {
  it('stays not known when nothing was answered and the next try is refused before it is looked for', async () => {
    core.reply('POST', path('a/send$'), () => { throw new TypeError('network') })
    show(); await settle(5); await open('Chat a')
    await write('hello')
    expect(document.querySelector('.uns')!.getAttribute('data-state')).toBe('unknown')
    core.reply('POST', path('a/send$'), () => new Refusal(404, 'not_found', 'The message it answers is not here any more.'))
    await press('Try again')
    expect(document.querySelector('.uns')!.getAttribute('data-state')).toBe('unknown')
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull()
    // Not connected then: it goes on once it is, with the key it had.
    core.reply('POST', path('a/send$'), () => new Refusal(502, 'unreachable', 'Not connected.'))
    await press('Try again')
    core.reply('POST', path('a/send$'), () => mine('a', 'n1', 'hello'))
    await stands('connected')
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
    expect(new Set(sends('a').map(key)).size).toBe(1)
  })

  it('stays not known when the next try certainly fails', async () => {
    core.reply('POST', path('a/send$'), () => new Refusal(504, 'not_known', 'x'))
    show(); await settle(5); await open('Chat a')
    await write('hello')
    core.reply('POST', path('a/send$'), () => new Refusal(423, 'locked', 'The vault is locked.'))
    await press('Try again')
    expect(document.querySelector('.uns')!.getAttribute('data-state')).toBe('unknown')
    expect(screen.getByText('The vault is locked. It is still not known whether the first try arrived. Look in the chat.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull()
  })

  it('says so, and is tried again with the same key, or removed', async () => {
    core.reply('POST', path('a/send$'), () => new Refusal(504, 'not_known', 'x'))
    show(); await settle(5); await open('Chat a')
    await write('hello')
    expect(screen.getByText('It is not known whether this arrived. Look in the chat before you send it again.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull()
    await press('Try again')
    expect(sends('a').map(key)).toEqual([key(sends('a')[0]), key(sends('a')[0])])
    await press('Remove')
    expect(bubbles('hello')).toHaveLength(0)
  })

  it('is settled by the news that it arrived', async () => {
    core.reply('POST', path('a/send$'), () => new Refusal(504, 'not_known', 'x'))
    show(); await settle(5); await open('Chat a')
    await write('hello')
    lines.a = [...lines.a, mine('a', 'n1', 'hello')]
    await tells('linked.message', { chat: 'a', mine: true, id: 'n1', key: key(sends('a')[0]) })
    expect(bubbles('hello')).toHaveLength(1)
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
  })

  it('is settled by the news that it did not', async () => {
    core.reply('POST', path('a/send$'), () => new Refusal(504, 'not_known', 'x'))
    show(); await settle(5); await open('Chat a')
    await write('hello')
    await tells('linked.not_sent', { chat: 'a', key: key(sends('a')[0]) })
    expect(document.querySelector('.uns')!.getAttribute('data-state')).toBe('failed')
  })

  it('is asked about again when the core stopped answering and is back', async () => {
    core.reply('POST', path('a/send$'), () => BREAKS)
    show(); await settle(5); await open('Chat a')
    await write('hello')
    expect(document.querySelector('.uns')!.getAttribute('data-state')).toBe('unknown')
    core.reply('POST', path('a/send$'), () => mine('a', 'n1', 'hello'))
    act(() => core.news.opens())
    act(() => core.news.breaks())
    act(() => { window.dispatchEvent(new Event('online')); core.news.opens() })
    await settle(60)
    expect(sends('a').map(key)).toEqual([key(sends('a')[0]), key(sends('a')[0])])
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
  })

  it('goes on after the window was closed while it was sent', async () => {
    core.reply('POST', path('b/send$'), () => LATER)
    const page = show(); await settle(5); await open('Chat a')
    core.reply('POST', path('a/send$'), () => LATER)
    await write('hello')
    const kept = Object.values(useUnsent.getState())[0]
    // As two windows left them that are closed by now. One is too old to be meant still: the person is asked.
    const left = (item: Partial<Unsent>) => localStorage.setItem(`demido.unsent.${item.key}`, JSON.stringify({ ...kept, ...item }))
    localStorage.removeItem(`demido.unsent.${kept.key}`)
    left({ key: 'k9', by: 'one', chat: 'b', path: '/linked/acc/chats/b/send' })
    left({ key: 'old', by: 'another', topic: 't', asked: 1, at: 1 })
    left({ key: 'older', by: 'another', topic: 'u', asked: 1, at: 1, state: 'queued', began: null })
    await reload(page)
    expect(sends('b').map(key)).toEqual(['k9'])
    expect(sends('a')).toHaveLength(1)
    const now = useUnsent.getState()
    expect([now.old.state, now.older.state]).toEqual(['unknown', 'failed'])
  })
})

describe('everything that is sent has a key', () => {
  it('a file, whose upload is kept for the next try', async () => {
    let n = 0
    core.reply('POST', /^\/linked\/acc\/uploads$/, () => ({ upload: `up${++n}` }))
    core.reply('POST', path('a/send$'), () => new Refusal(502, 'upstream', 'No.'))
    show(); await settle(5); await open('Chat a')
    act(() => changeWaiting('chat/acc/a/', () => [{ file: new File(['x'], 'mine.pdf', { type: 'application/pdf' }), kind: 'document' }, { file: new File(['y'], 'two.pdf'), kind: 'document' }]))
    fireEvent.change(box(), { target: { value: 'both' } })
    await press('Send')
    expect(sends('a').map((s) => s.body)).toEqual([expect.objectContaining({ text: 'both', file: expect.objectContaining({ upload: 'up1', name: 'mine.pdf', mime: 'application/pdf' }) })])
    await press('Try again')
    expect(sends('a')[1].body).toEqual(sends('a')[0].body)
    expect(n).toBe(1)
    // Its file goes back in the box with its words.
    fireEvent.click(screen.getAllByRole('button', { name: 'Edit' })[0]); await settle(5)
    expect(box().value).toBe('both')
    expect(useWaiting.getState()['chat/acc/a/'].map((f) => f.file.name)).toEqual(['mine.pdf'])
  })

  it('several photos, which go as one album where the service has such, each uploaded once', async () => {
    const service = (id: string) => render(<MemoryRouter><Chats account={{ ...account, service: id }} svc={{ id, name: id, icon: MessageCircle } as never} onRemove={() => {}} /></MemoryRouter>)
    const photo = (name: string, kind: 'image' | 'document' = 'image') => ({ file: new File([name], name, { type: kind === 'image' ? 'image/jpeg' : 'application/pdf' }), kind, width: 4, height: 3 })
    let n = 0, down = true
    core.reply('POST', /uploads$/, () => { if (n === 1 && down) throw new Refusal(503, 'busy_disk', 'The disk is busy.'); return { upload: `up-${++n}` } })
    core.reply('POST', path('a/send$'), () => mine('a', 'a9', 'Two herons', { media: { kind: 'image' } as Line['media'], extra: { album: 'al' } }))
    const page = service('telegram'); await open('Chat a')
    act(() => useWaiting.setState({ 'chat/acc/a/': [photo('one.jpg'), photo('two.jpg'), photo('list.pdf', 'document')] }))
    await write('Two herons')
    // The second could not be given: nothing went, and what waits is still one album.
    expect(sends('a')).toHaveLength(0)
    expect(Object.values(useUnsent.getState()).map((i) => [i.state, i.more?.length ?? 0])).toEqual([['failed', 1], ['failed', 0]])
    down = false
    await press('Try again'); await settle(60)
    const [album, list] = sends('a').map((a) => a.body as { text: string; file: { upload: string; name: string }; more?: { upload: string }[] })
    expect([album!.text, album!.file.upload, album!.more!.map((f) => f.upload)]).toEqual(['Two herons', 'up-1', ['up-2']])
    expect([list!.text, list!.file.name, list!.more]).toEqual(['', 'list.pdf', undefined])
    page.unmount()
    // WhatsApp's are each a message of their own.
    act(() => useUnsent.setState({}, true))
    show(); await open('Chat a')
    act(() => useWaiting.setState({ 'chat/acc/a/': [photo('one.jpg'), photo('two.jpg')] }))
    const before = sends('a').length
    await write('Both'); await settle(60)
    expect(sends('a').slice(before).map((a) => (a.body as { more?: unknown }).more)).toEqual([undefined, undefined])
  })

  it('a file the core no longer has, which is given again', async () => {
    let n = 0
    core.reply('POST', /^\/linked\/acc\/uploads$/, () => ({ upload: `up${++n}` }))
    core.reply('POST', path('a/send$'), () => new Refusal(502, 'upstream', 'No.'))
    show(); await settle(5); await open('Chat a')
    act(() => changeWaiting('chat/acc/a/', () => [{ file: new File(['x'], 'mine.pdf'), kind: 'document' }]))
    await press('Send')
    core.reply('POST', path('a/send$'), (body) => ((body as { file: { upload: string } }).file.upload === 'up1' ? new Refusal(422, 'invalid', 'The file is not here any more: add it again.') : mine('a', 'n1', '', { media: { kind: 'document' } })))
    await press('Try again'); await settle(20)
    expect(sends('a').map((s) => (s.body as { file: { upload: string } }).file.upload)).toEqual(['up1', 'up1', 'up2'])
    expect(new Set(sends('a').map(key)).size).toBe(1)
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
  })

  it('a card, which cannot go back in the box and so is not lost by "Edit"', async () => {
    core.reply('GET', /\/contacts$/, () => [{ id: 'm', name: 'Mary', phone: '+447700900123' }])
    core.reply('POST', path('a/send$'), () => new Refusal(502, 'upstream', 'No.'))
    show(); await settle(5); await open('Chat a')
    await press('Attach')
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Contact' })); await settle(20)
    fireEvent.click(await screen.findByRole('checkbox', { name: /Mary/ }))
    fireEvent.click(screen.getAllByRole('button', { name: 'Send' }).at(-1)!); await settle(20)
    expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull()
  })

  it('a poll, and a message forwarded to two chats', async () => {
    core.reply('POST', path('a/send$'), () => LATER)
    core.reply('POST', path('a/messages/a1/forward$'), () => LATER)
    show(); await settle(5); await open('Chat a')
    fireEvent.contextMenu(bubbles('Said in a')[0]); await settle(20)
    fireEvent.click(screen.getByText(/^Forward/)); await settle(20)
    for (const box of screen.getAllByRole('checkbox')) fireEvent.click(box)
    await press('Forward to 2 chats')
    const asked = core.all('POST', path('a/messages/a1/forward$'))
    expect(asked.map((x) => (x.body as { to: string[] }).to)).toEqual([['a'], ['b']])
    expect(new Set(asked.map(key)).size).toBe(2)
    // The one to this chat is shown in it, and goes once its line is there.
    expect(document.querySelectorAll('.uns')).toHaveLength(1)
    lines.a = [...lines.a, mine('a', 'f1', 'Said in a', { forwarded: true })]
    await tells('linked.message', { chat: 'a', mine: true, id: 'f1', key: `${key(asked[0])}:a1:a` })
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
    expect(bubbles('Said in a')).toHaveLength(2)
  })

  it('a comment, which waits under its post when it does not go', async () => {
    const post = line('a', 'p1', 'A post')
    core.reply('GET', path('a/messages/p1/comments'), () => [])
    core.reply('POST', path('a/messages/p1/comments$'), () => new Refusal(502, 'upstream', 'No.'))
    render(<MemoryRouter><Comments account="acc" post={post} name="Channel" standing={null} onClose={() => {}} onOpen={() => {}} /></MemoryRouter>); await settle(5)
    await write('well said')
    await press('Try again')
    const asked = core.all('POST', path('a/messages/p1/comments$'))
    expect(asked.map(key)).toEqual([key(asked[0]), key(asked[0])])
    core.reply('POST', path('a/messages/p1/comments$'), () => mine('g', 'c1', 'well said'))
    await press('Try again')
    expect(document.querySelectorAll('.wa__comment')).toHaveLength(1)
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
  })

  it('a comment, which stays when Telegram does not list it at once', async () => {
    core.reply('GET', path('a/messages/p1/comments'), () => [])
    core.reply('POST', path('a/messages/p1/comments$'), () => LATER)
    render(<MemoryRouter><Comments account="acc" post={line('a', 'p1', 'A post')} name="Channel" standing={null} onClose={() => {}} onOpen={() => {}} /></MemoryRouter>); await settle(5)
    await write('well said')
    const asked = core.last('POST', path('a/messages/p1/comments$'))
    await tells('linked.message', { chat: 'g', mine: true, id: 'c1', key: key(asked) })
    expect(document.querySelectorAll('.wa__comment')).toHaveLength(1)
    await asked.answer(mine('g', 'c1', 'well said')); await settle(20)
    expect(document.querySelectorAll('.wa__comment')).toHaveLength(1)
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
  })

  it('a status, which can be changed when it was not posted', async () => {
    core.reply('POST', /^\/linked\/acc\/stories$/, () => new Refusal(502, 'upstream', 'No.'))
    render(<MemoryRouter><StoryComposer account="acc" service="whatsapp" onClose={() => {}} /></MemoryRouter>); await settle(5)
    fireEvent.change(screen.getByPlaceholderText('Type a status'), { target: { value: 'At sea' } })
    await press('Post')
    const [kept] = Object.values(useUnsent.getState())
    expect([kept.what, kept.state, kept.look.text]).toEqual(['story', 'failed', 'At sea'])
    expect(key(core.last('POST', /stories$/))).toBe(kept.key)
  })

  it('an answer to a status: its words stay in the box until it went', async () => {
    const story = { who: 'w', who_name: 'Ann', id: 's1', at: Date.now(), expires: Date.now() + 1e6, text: 'Hi', media: null, extra: null, seen: true, mine: false, file: false }
    core.reply('POST', /reply$/, () => BREAKS)
    render(<MemoryRouter><StoryViewer account="acc" service="WhatsApp" people={[{ who: 'w', name: 'Ann', mine: false, unseen: false, stories: [story] }]} start="w" onClose={() => {}} onChanged={() => {}} /></MemoryRouter>); await settle(5)
    const answer = screen.getByLabelText<HTMLInputElement>('Answer Ann')
    fireEvent.change(answer, { target: { value: 'Nice' } })
    await press('Send')
    expect(answer.value).toBe('Nice')
    expect(screen.getByRole('alert').textContent).toMatch(/not known whether this arrived/)
    core.reply('POST', /reply$/, () => true)
    await press('Try again')
    const asked = core.all('POST', /reply$/)
    expect(asked.map(key)).toEqual([key(asked[0]), key(asked[0])])
    expect(answer.value).toBe('')
    fireEvent.change(answer, { target: { value: 'Nice' } })
    await press('Send')
    expect(key(core.last('POST', /reply$/))).not.toBe(key(asked[0]))
  })

  it('a scheduled message, which is asked for again as the same one', async () => {
    core.reply('POST', path('a/schedule$'), () => BREAKS)
    show(); await settle(5); await open('Chat a')
    fireEvent.change(box(), { target: { value: 'later' } })
    const later = async () => { fireEvent.click(screen.getByRole('button', { name: 'Send options' })); await settle(20); fireEvent.click(screen.getByText('Send later…')); await settle(20) }
    await later()
    await press('Schedule')
    expect(screen.getByText(/not known whether it was scheduled/)).toBeTruthy()
    expect(box().value).toBe('later')
    core.reply('POST', path('a/schedule$'), () => ({ chat: 'a', id: 's1', at: 1, text: 'later', carries: null, state: 'waiting', problem: null }))
    await press('Schedule')
    const asked = core.all('POST', path('a/schedule$'))
    expect(asked).toHaveLength(2)
    expect(key(asked[1])).toBe(key(asked[0]))
    expect(box().value).toBe('')
  })
})

describe('an account that is linked again', () => {
  it('has what was typed to its chats and what did not go', async () => {
    core.reply('POST', path('a/send$'), () => new Refusal(502, 'upstream', 'No.'))
    show(); await settle(5); await open('Chat a')
    await write('hello')
    fireEvent.change(box(), { target: { value: 'half a' } }); await settle()
    act(() => moveTo('acc', 'new')); await settle()
    expect(draftOf('chat/new/a/', '')).toBe('half a')
    expect(Object.values(useUnsent.getState()).map((i) => [i.account, i.path])).toEqual([['new', '/linked/new/chats/a/send']])
  })
})

it('keeps the file of a message until it went', async () => {
  core.reply('POST', /^\/linked\/acc\/uploads$/, () => ({ upload: 'u' }))
  core.reply('POST', path('a/send$'), () => LATER)
  show(); await settle(5); await open('Chat a')
  act(() => changeWaiting('chat/acc/a/', () => [{ file: new File(['x'], 'mine.pdf'), kind: 'document' }]))
  await press('Send')
  const k = key(sends('a')[0])
  expect((await fileOf(k))?.name).toBe('mine.pdf')
  await sends('a')[0].answer(mine('a', 'n1', '', { media: { kind: 'document' } })); await settle(20)
  expect(await fileOf(k)).toBeNull()
})
