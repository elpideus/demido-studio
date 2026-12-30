/* The one search across all of Demido (DECISIONS I38): what is found and in which order, the keyboard, what is chosen
   when a later answer comes in, looking through one kind, and where each thing opens. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MessageSquare, Settings, Mail } from 'lucide-react'
import { MemoryRouter, Route, Routes, useLocation, useNavigate, type NavigateFunction } from 'react-router'
import type { CoreSettings } from '@/data/core'
import { useBrowser } from '@/data/browser'
import { answers, isNear, near, pieces, score } from '@/data/find'
import { useReal, type CoreSession } from '@/data/real-sessions'
import type { Answer, Hit, Part } from '@/data/search-all'
import { useSettings } from '@/data/settings'
import { useToasts } from '@/data/toasts'
import { counts, grouped, kindNamed, ownRows, placeOf, rowOf, together, ways, type Row } from '@/desktop/found'
import { ASKED, newTalk, useTalk } from '@/data/desk'
import { draftOf, setDraft } from '@/data/drafts'
import { Home } from '@/desktop/home'
import { open, useDesk, useTold } from '@/desktop/store'
import { Launcher, showLauncher, useLauncher, type Launch } from '@/desktop/launcher'
import { TooltipProvider } from '@/ui'
import { OTHER_WORDS } from '@/features/settings/words'
import { Browser } from '@/features/browser'
import { useSearched } from '@/ui/searched'
import { FakeCore, LATER, Refusal, settle } from './fake-core'

const NONE: Answer = { hits: [], found: [], missed: [], elsewhere: [] }
const hit = (h: Partial<Hit> & Pick<Hit, 'kind' | 'key' | 'title'>): Hit => ({ who: null, mine: false, within: null, text: null, near: [], at: null, score: 25, open: {}, ...h })
const session = (id: string, title: string, more: Partial<Hit> = {}) => hit({ kind: 'session', key: `session:${id}`, title, score: 90, open: { of: id }, ...more })
const mail = (uid: number, subject: string, more: Partial<Hit> = {}) => hit({ kind: 'mail', key: `mail:home:INBOX:${uid}`, title: subject, who: 'Ada Keller', score: 60, open: { of: 'home', folder: 'INBOX', id: String(uid) }, ...more })
const message = (id: string, text: string, more: Partial<Hit> = {}) => hit({ kind: 'message', key: `message:wa:1:${id}`, title: 'Mara', text, open: { of: 'wa', among: 'whatsapp', chat: '1', id }, ...more })
const answer = (hits: Hit[], more: Partial<Answer> = {}): Answer => ({ ...NONE, hits, ...more })
const many = (part: Part, found: number, of: string | null = null, among: string | null = null, name: string | null = null) => ({ part, among, of, name, found })

describe("a person's own words", () => {
  const by = (words: string) => Object.entries(OTHER_WORDS).filter(([, also]) => answers(words, '', also)).map(([id]) => id)
  it('finds a setting said as a wish or a question', () => {
    expect(by('stop asking me')).toContain('permissions.level')
    expect(by('make it quieter')).toContain('voice.bargeIn')
    expect(by('where are my files')).toEqual(expect.arrayContaining(['models.downloadTo', 'models.folders', 'notes.vault']))
    expect(by('turn off dark mode')).toContain('appearance.theme')
    expect(by('bigger text')).toContain('appearance.textSize')
  })
  it('leaves the small words out only when there are others, and only when they are nowhere', () => {
    expect(answers('the', 'Markets', 'stocks')).toBe(0)
    expect(answers('where are my stocks', 'Markets', 'stocks')).toBeGreaterThan(0)
    expect(answers('where are my shoes', 'Markets', 'stocks')).toBe(0)
  })
  it('gives each its place by the numbers the core uses', () => {
    const order = [score('mail', 'Mail'), score('mail', 'Mail rules'), score('rul ma', 'Mail rules'), score('ail', 'Mail'), score('post', 'Mail', 'post')]
    expect(order).toEqual([100, 90, 80, 65, 45])
    expect(score('post', 'Mail', 'post', 78)).toBe(78)
  })
  it('forgives one letter in a longer word', () => {
    for (const typed of ['settigs', 'setings', 'settinngs', 'setitngs', 'settimg']) expect(isNear(typed, 'settings'), typed).toBe(true)
    for (const typed of ['sett', 'zettings', 'sttngs']) expect(isNear(typed, 'settings'), typed).toBe(false)
    expect(near('trip to lizbon', 'Trip to Lisbon')).toEqual(['lisbon'])
    expect(near('trip to porto', 'Trip to Lisbon')).toBeNull()
  })
  it('marks what was found, whatever its capitals and accents, and leaves the text as it is', () => {
    const marked = (...of: Parameters<typeof pieces>) => pieces(...of).filter(([, m]) => m).map(([t]) => t)
    expect(marked('Perché PIOVE a Città Alta', 'piove citta')).toEqual(['PIOVE', 'Città'])
    expect(marked('The two rooms, and two more', '"two rooms" -more')).toEqual(['two rooms'])
    expect(marked('Trip to Lisbon', 'lizbon', ['Lisbon'])).toEqual(['Lisbon'])
    expect(marked('a banana', 'a')).toEqual(['a'])
    for (const text of ['İstanbul’da çay', 'e\u0301te\u0301', '日本 🍣 sushi', '']) expect(pieces(text, 'te sushi i').map(([t]) => t).join('')).toBe(text)
  })
})

describe('the order', () => {
  const rows = (...hits: Hit[]) => together([], answer(hits), null)
  it('has the best first whatever their kind, then each kind under its heading, each thing once', () => {
    const groups = grouped(rows(mail(1, 'Your flight to Lisbon'), session('a', 'Lisbon', { score: 100 }), message('m', 'lisbon was lovely'), session('b', 'Bread', { score: 25, text: 'to Lisbon' })), null, null)
    expect(groups.map((g) => [g.id, g.rows.map((r) => r.title)])).toEqual([['best', ['Lisbon', 'Your flight to Lisbon']], ['sessions', ['Bread']], ['chats', ['Mara']]])
  })
  it('shows one best when nothing is named so', () => {
    expect(grouped(rows(message('m', 'x', { score: 29 }), mail(1, 'y', { score: 24 })), null, null)[0].rows.map((r) => r.kind)).toEqual(['chats'])
  })
  it('keeps what is shown where it is when more comes', () => {
    const before = grouped(rows(session('a', 'Lisbon')), null, null)
    const shown = { best: before[0].rows.map((r) => r.key), keys: before.flatMap((g) => g.rows.map((r) => r.key)) }
    const after = grouped(rows(hit({ kind: 'note', key: 'note:v:L.md', title: 'Lisbon', score: 109 }), session('a', 'Lisbon'), session('c', 'Lisbon again', { score: 99 })), null, shown)
    expect(after[0].rows[0].key).toBe('session:a')
    expect(after.flatMap((g) => g.rows)).toHaveLength(3)
  })
  it('counts what is not shown, and leads to all of it where that is', () => {
    const a = answer([mail(1, 'Lisbon'), message('m', 'lisbon')], { found: [many('mail', 24), many('chats', 9, 'wa', 'whatsapp'), many('chats', 12, 'tg', 'telegram')] })
    const all = together([], null, a)
    expect(counts(all, a).get('chats')).toBe(21)
    expect(ways('mail', 'to lisbon', 1, all, a)).toEqual([{ key: 'all:/email', label: 'All 24 in Mail', path: '/email?q=to%20lisbon' }])
    expect(ways('chats', 'lisbon', 1, all, a).map((w) => [w.label, w.path])).toEqual([['All 12 in Telegram', '/messages/telegram?q=lisbon&account=tg'], ['All 9 in WhatsApp', '/messages/whatsapp?q=lisbon&account=wa']])
    expect(ways('mail', 'lisbon', 24, all, a)).toEqual([])
    const server = { ...a, elsewhere: [{ part: 'mail' as const, of: 'home', name: 'home@mail.example' }] }
    expect(ways('mail', 'lisbon', 24, all, server)[0].label).toBe('Look through older mail too')
  })
  it('leads to each account and each vault by itself, with its own count and its name', () => {
    const a = answer([message('m', 'lisbon'), hit({ kind: 'note', key: 'note:v:L.md', title: 'Lisbon', open: { of: 'v', id: 'L.md' } })], { found: [
      many('chats', 3, 't1', 'telegram', 'Ada'), many('chats', 12, 't2', 'telegram', 'Work'), many('notes', 2, 'v 1', null, 'Garden'), many('notes', 5, 'w', null, 'Travel'),
    ] })
    const all = together([], null, a), labels = (kind: 'chats' | 'notes', shown = 1) => ways(kind, 'lisbon', shown, all, a).map((w) => [w.label, w.path])
    expect(labels('chats')).toEqual([['All 12 in Telegram · Work', '/messages/telegram?q=lisbon&account=t2'], ['All 3 in Telegram · Ada', '/messages/telegram?q=lisbon&account=t1']])
    expect(labels('notes')).toEqual([['All 5 in the Vault · Travel', '/vault/w?q=lisbon'], ['All 2 in the Vault · Garden', '/vault/v%201?q=lisbon']])
    expect(labels('notes', 7)).toEqual([])
    expect(new Set(ways('chats', 'lisbon', 1, all, a).map((w) => w.key)).size).toBe(2)
  })
  it('shows three of many accounts, and the rest behind their kind alone', () => {
    const a = answer([message('m', 'lisbon')], { found: [many('chats', 3, 'a', 'telegram', 'Ada'), many('chats', 9, 'b', 'telegram', 'Bea'), many('chats', 1, 'c', 'whatsapp'), many('chats', 7, 'd', 'discord'), many('chats', 2, 'e', 'telegram', 'Eva')] })
    const all = together([], null, a)
    expect(ways('chats', 'lisbon', 1, all, a).map((w) => [w.label, w.only])).toEqual([['All 9 in Telegram · Bea', undefined], ['All 7 in Discord', undefined], ['All 3 in Telegram · Ada', undefined], ['3 more in 2 other accounts', 'chats']])
    expect(ways('chats', 'lisbon', 1, all, a, true).map((w) => w.label)).toEqual(['All 9 in Telegram · Bea', 'All 7 in Discord', 'All 3 in Telegram · Ada', 'All 2 in Telegram · Eva', 'All 1 in WhatsApp'])
  })
})

describe('where a thing opens', () => {
  it('is the very thing', () => {
    const at = (h: Partial<Hit> & Pick<Hit, 'kind'>) => placeOf(hit({ key: 'k', title: 't', ...h }))
    expect(at({ kind: 'session', open: { of: 's 1', id: 'm', hit: 'Lisbon' } })).toEqual({ path: '/sessions/s%201', state: { at: 'm', hit: 'Lisbon' } })
    expect(at({ kind: 'message', open: { of: 'wa', among: 'whatsapp', chat: '39@s.net', id: 'A&B' } }).path).toBe('/messages/whatsapp?account=wa&chat=39%40s.net&message=A%26B')
    expect(at({ kind: 'mail', open: { of: 'g', folder: '[Gmail]/All Mail', id: '7' } }).path).toBe('/email/g/%5BGmail%5D%2FAll%20Mail?m=g%2F%5BGmail%5D%2FAll%20Mail%2F7')
    expect(at({ kind: 'note', open: { of: 'v', id: 'Travel/Plans #1.md', line: 3 } })).toEqual({ path: '/vault/v/Travel/Plans%20%231.md', state: { line: 3 } })
    expect(at({ kind: 'file', open: { of: 'p', id: 'a b/c.pdf' } }).path).toBe('/files?place=p&open=a%20b%2Fc.pdf')
    expect(at({ kind: 'model', open: { id: 'maker/small' } }).path).toBe('/models/here/maker/small')
    expect(at({ kind: 'bookmark', open: { id: 'https://a.example/b?c=1&d=2#e' } }).path).toBe('/browser?open=https%3A%2F%2Fa.example%2Fb%3Fc%3D1%26d%3D2%23e')
    expect(at({ kind: 'page', open: { id: 'https://a.example/' } }).path).toBe('/browser?open=https%3A%2F%2Fa.example%2F')
  })
  it('asks about a chat, a mail and a file, and never about a secret chat', () => {
    expect(rowOf(message('m', 'x')).about).toEqual({ kind: 'chat', named: 'whatsapp/wa:1', title: 'Mara' })
    const inOther = rowOf(message('m', 'x', { open: { of: 'wa2', among: 'whatsapp', chat: '1', id: 'm' } })).about
    expect(inOther, 'the same chat in another account is another').toMatchObject({ named: 'whatsapp/wa2:1' })
    expect(rowOf(message('m', 'x', { open: { of: 'tg', among: 'telegram', chat: 'secret:4', id: 'm' } })).about).toBeUndefined()
    expect(rowOf(session('a', 'A')).about).toBeUndefined()
  })
  it('puts an app first by what a person calls it, before what has the word in its name, and its settings last', () => {
    const own = { apps: [{ key: 'email', app: 'email', title: 'Email', icon: Mail, path: '/email' }], also: { email: 'mail inbox' }, settings: [{ id: 'email.models', name: 'Let models read your mail', words: '', section: 'Email', sectionId: 'email', icon: Mail }], tools: [], providers: [], sessions: [{ id: 'a', title: 'Mail rules' }], doings: [] }
    expect(ownRows('mail', own).sort((a, b) => b.score - a.score).map((r) => r.title)).toEqual(['Email', 'Mail rules', 'Let models read your mail', 'Email'])
  })
  it('finds a model server of the person\'s own, and the models chosen on it', () => {
    const own = { apps: [], also: {}, settings: [], tools: [], providers: [{ id: 'own/desk', name: 'The desk upstairs', chosen: [{ id: 'own/desk/gemma', name: 'gemma' }] }], sessions: [], doings: [] }
    for (const words of ['upstairs', 'lm studio']) expect(ownRows(words, own).map((r) => [r.title, r.path])).toContainEqual(['The desk upstairs', '/providers/own/desk'])
    expect(ownRows('gemma', own).map((r) => [r.where, r.path])).toEqual([['Through The desk upstairs', '/providers/own/desk']])
  })
  it('names who said it, but a channel only once', () => {
    expect(rowOf(message('m', 'hello', { who: 'Ada' })).text).toBe('Ada: hello')
    expect(rowOf(message('m', 'hello', { who: 'Mara' })).text).toBe('hello')
    expect(rowOf(message('m', 'hello', { mine: true })).text).toBe('You: hello')
  })
  it('knows a kind by what a person calls it', () => {
    expect(['mail', 'Emails', 'whatsapp', 'notes', 'folders', 'lisbon', ''].map(kindNamed)).toEqual(['mail', 'mail', 'chats', 'notes', 'files', null, null])
  })
})

/* ───────── by keyboard ───────── */

const APPS: Launch[] = [
  { key: 'sessions', app: 'sessions', title: 'Sessions', icon: MessageSquare, path: '/sessions' }, { key: 'email', app: 'email', title: 'Email', icon: Mail, path: '/email' }, { key: 'settings', app: 'settings', title: 'Settings', icon: Settings, path: '/settings' },
]
let core: FakeCore
const went = vi.fn(), opened = vi.fn()
const box = () => screen.getByRole<HTMLInputElement>('combobox')
const options = () => screen.queryAllByRole('option')
const chosen = () => document.getElementById(box().getAttribute('aria-activedescendant') ?? '')?.querySelector('b')?.textContent ?? null
const press = (key: string, how: object = {}) => act(async () => { fireEvent.keyDown(box(), { key, ...how }) })
const type = (words: string) => act(async () => { fireEvent.change(box(), { target: { value: words } }) })
const asked = (deep: boolean) => core.all('GET', /^\/search\?/).filter((a) => a.path.includes('deep=true') === deep)
const show = async (desktop = true) => {
  showLauncher(true)
  render(<TooltipProvider><Launcher all={APPS} desktop={desktop} onOpen={opened} go={went} /></TooltipProvider>)
  await settle()
}

beforeEach(() => {
  core = new FakeCore()
  went.mockClear()
  opened.mockClear()
  core.reply('GET', /^\/search\?/, () => LATER)
  core.reply('GET', /./, () => new Refusal(404, 'not_found', 'Not in this test.'))
  core.reply('GET', /^\/search\?/, () => LATER)
  const def = (id: string, label: string) => ({ def: { id, section: 'appearance', label, desc: '', details: null, kind: { type: 'switch' }, default: true, built: true }, value: true, changed: false })
  const known: CoreSettings = { sections: [{ id: 'appearance', title: 'Appearance', lead: null }], settings: [def('appearance.theme', 'Light or dark'), def('appearance.textSize', 'Text size')] as CoreSettings['settings'] }
  useSettings.setState({ core: Object.fromEntries(known.settings.map((s) => [s.def.id, s])), sections: known.sections })
  useReal.setState({ list: [{ id: 'a', title: 'Trip to Lisbon', updated_at: 5 }] as CoreSession[] })
  useToasts.setState({ toasts: [] })
  newTalk()
  useTalk.setState({ open: false, sending: false })
})

describe('the search by keyboard', () => {
  it('has every app with no words, and asks the core nothing', async () => {
    await show()
    expect(options().map((o) => o.textContent)).toEqual(['Sessions', 'Email', 'Settings'])
    expect(document.activeElement).toBe(box())
    await settle(250)
    expect(core.all('GET', /^\/search/)).toEqual([])
    await press('ArrowRight')
    await press('Enter')
    expect(opened).toHaveBeenCalledWith(APPS[1])
    expect(useLauncher.getState().shown).toBe(false)
  })

  it('shows at once what the window knows, and opens a setting on its page', async () => {
    await show()
    await type('font size')
    expect(chosen()).toBe('Text size')
    await press('Enter')
    expect(went).toHaveBeenCalledWith('/settings/appearance/appearance.textSize', expect.objectContaining({ fresh: false }))
  })

  it('does what can be done from here, with its setting beside it', async () => {
    core.reply('PUT', /^\/settings\//, () => ({}))
    await show()
    await type('dark mode')
    expect(options().slice(0, 2).map((o) => o.querySelector('b')?.textContent)).toEqual(['Dark theme', 'Light or dark'])
    await press('Enter')
    await settle(250)
    expect(core.last('PUT', /^\/settings\/appearance\.theme/).body).toMatchObject({ value: 'dark' })
    expect(went).not.toHaveBeenCalled()
  })

  it('keeps what is chosen when later answers come, and only then goes on from it', async () => {
    await show()
    await type('lisbon')
    await settle(250)
    await asked(false)[0].answer(answer([session('a', 'Trip to Lisbon', { score: 80 }), hit({ kind: 'note', key: 'note:v:Lisbon.md', title: 'Lisbon', score: 109, open: { of: 'v', id: 'Lisbon.md' } })]))
    expect(chosen()).toBe('Lisbon')
    await press('ArrowDown')
    expect(chosen()).toBe('Trip to Lisbon')
    await asked(true)[0].answer(answer([
      hit({ kind: 'file', key: 'file:p:Lisbon', title: 'Lisbon', score: 109, open: { of: 'p', id: 'Lisbon' } }), session('a', 'Trip to Lisbon', { score: 80 }), session('b', 'Lisbon', { score: 100 }),
      hit({ kind: 'note', key: 'note:v:Lisbon.md', title: 'Lisbon', score: 109, open: { of: 'v', id: 'Lisbon.md' } }), mail(4, 'Flight to Lisbon'),
    ]))
    expect(chosen()).toBe('Trip to Lisbon')
    // What was there is where it was, though a file and a session of that very name are better now; those come after it.
    expect(options().map((o) => o.textContent)).toEqual([
      expect.stringMatching(/^Lisbon.*Note/), expect.stringMatching(/^Trip to Lisbon.*Session/), expect.stringMatching(/^Lisbon/), expect.anything(), expect.anything(), 'Ask Demido: “lisbon”',
    ])
    await press('Enter')
    expect(went).toHaveBeenLastCalledWith('/sessions/a', expect.anything())
  })

  it('does not put a hit under the first Enter that was meant for another', async () => {
    await show()
    await type('lisbon')
    await settle(250)
    await asked(false)[0].answer(answer([session('a', 'Trip to Lisbon', { score: 80 })]))
    const first = chosen()
    await asked(true)[0].answer(answer([session('z', 'Lisbon', { score: 109 }), session('a', 'Trip to Lisbon', { score: 80 })]))
    expect(chosen()).toBe(first)
  })

  it('goes round with the arrows, and by headings with the page keys, to Demido at the end', async () => {
    await show()
    await type('lisbon')
    await settle(250)
    await asked(true)[0].answer(answer([session('a', 'Trip to Lisbon', { score: 80 }), mail(1, 'Rail', { score: 24, text: 'to Lisbon' }), mail(2, 'Hotel', { score: 23, text: 'in Lisbon' })]))
    await press('PageDown')
    expect(chosen()).toBe('Rail')
    await press('PageDown')
    expect(chosen()).toBe('Ask Demido: “lisbon”')
    await press('ArrowDown')
    expect(chosen()).toBe('Trip to Lisbon')
    await press('ArrowUp')
    expect(chosen()).toBe('Ask Demido: “lisbon”')
  })

  it('looks through one kind with Tab, says so, and through everything again', async () => {
    await show()
    await type('mail lisbon')
    await press('Tab')
    expect(box().value).toBe('lisbon')
    await settle(250)
    const only = asked(true).at(-1)!
    expect(only.path).toContain('kinds=mail')
    await only.answer(answer([mail(1, 'Lisbon'), mail(2, 'To Lisbon')], { found: [many('mail', 2)] }))
    expect(screen.getByRole('button', { name: /^Mail/, pressed: true })).toBeTruthy()
    expect(screen.getByText('2 found, only mail')).toBeTruthy()
    expect(options().map((o) => o.querySelector('b')?.textContent)).toEqual(['Lisbon', 'To Lisbon', 'Ask Demido: “lisbon”'])
    await press('Escape')
    expect(useLauncher.getState().shown).toBe(true)
    expect(screen.getByRole('button', { name: 'Everything', pressed: true })).toBeTruthy()
    await press('Escape')
    expect(useLauncher.getState().shown).toBe(false)
  })

  it('opens in another window with Ctrl+Enter, and there is none in the classic view', async () => {
    await show()
    await type('lisbon')
    await press('Enter', { ctrlKey: true })
    expect(went).toHaveBeenLastCalledWith('/sessions/a', expect.objectContaining({ fresh: true }))
  })
  it('opens in its one place in the classic view', async () => {
    await show(false)
    await type('lisbon')
    await press('Enter', { ctrlKey: true })
    expect(went).toHaveBeenLastCalledWith('/sessions/a', expect.objectContaining({ fresh: false }))
  })

  it('holds an Enter that comes before anything was found, for the first that is', async () => {
    await show()
    await type('piove')
    expect(chosen()).toBeNull()
    await press('Enter')
    expect(went).not.toHaveBeenCalled()
    await settle(250)
    await asked(true)[0].answer(answer([message('m7', 'Sai perché PIOVE?')]))
    expect(went).toHaveBeenCalledWith('/messages/whatsapp?account=wa&chat=1&message=m7', expect.anything())
  })

  it('gives words that are nowhere to Demido, not to the mail server', async () => {
    await show()
    await type('zzqx')
    await press('Enter')
    await settle(250)
    await asked(true)[0].answer(answer([], { elsewhere: [{ part: 'mail', of: 'home', name: 'home@mail.example' }] }))
    expect(went).not.toHaveBeenCalled()
    expect(useLauncher.getState().shown).toBe(false)
    expect(core.all('POST', /^\/sessions$/)).toHaveLength(1)
  })

  it('offers to look through the kind that was named, when the words as they are find nothing', async () => {
    await show()
    await type('mail invoice')
    await settle(250)
    await asked(true)[0].answer(NONE)
    expect(chosen()).toBe('Look for “invoice” only in mail')
    await press('Enter')
    expect(box().value).toBe('invoice')
    expect(screen.getByRole('button', { name: /^Mail/, pressed: true })).toBeTruthy()
  })

  it('gives a question to Demido, whatever is found', async () => {
    await show()
    await type('What is a trip to Lisbon?')
    expect(chosen()).toBe('Ask Demido: “What is a trip to Lisbon?”')
  })

  it('stops the search before it when the person types on, and never shows its answer', async () => {
    await show()
    await type('lis')
    await settle(60)
    await type('porto')
    await settle(60)
    expect(asked(false).map((a) => new URLSearchParams(a.path.split('?')[1]).get('q'))).toEqual(['lis', 'porto'])
    expect(asked(false).map((a) => a.stopped())).toEqual([true, false])
    await asked(false)[0].answer(answer([session('late', 'Lis, late')]))
    expect(screen.queryByText('Lis, late')).toBeNull()
  })

  it('says which part did not answer, and asks again', async () => {
    await show()
    await type('lisbon')
    await settle(250)
    await asked(true)[0].answer(answer([], { missed: [{ part: 'mail', slow: true, why: 'It did not answer in time.' }] }))
    const said = screen.getByText(/Mail: It did not answer in time\./)
    await act(async () => { fireEvent.click(within(said).getByRole('button', { name: 'Try again' })) })
    await settle(250)
    expect(asked(true)).toHaveLength(2)
  })

  it('still finds what the window knows when the core does not answer', async () => {
    core.reply('GET', /^\/search\?/, () => new Refusal(500, 'broken', 'The disk is gone.'))
    await show()
    await type('lisbon')
    await settle(250)
    expect(chosen()).toBe('Trip to Lisbon')
    expect(screen.getByText(/Only what this window knows was searched\. The disk is gone\./)).toBeTruthy()
  })
})

it('asks about a thing itself, in a session of its own', async () => {
  const { useProviders } = await import('@/data/providers')
  const { useLocal } = await import('@/data/local-models')
  useProviders.setState({ providers: [] })
  useLocal.setState({ list: { models: [{ id: 'small', state: 'unloaded' }], engine: {} } as never })
  core.reply('POST', /^\/ask$/, () => ({ id: 'new' }))
  await show()
  await type('flight')
  await settle(250)
  await asked(true)[0].answer(answer([mail(1, 'Your flight')]))
  await press('Enter', { altKey: true })
  expect(box().getAttribute('aria-label')).toBe('Ask about Your flight')
  await press('Escape')
  expect(box().value, 'the search is there again').toBe('flight')
  await settle(250)
  await asked(true).at(-1)!.answer(answer([mail(1, 'Your flight')]))
  await press('Enter', { altKey: true })
  await type('When does it leave?')
  await press('Enter')
  await settle(20)
  expect(core.last('POST', /^\/ask$/).body).toEqual({ about: { kind: 'mail', account: 'home', folder: 'INBOX', uid: 1 }, question: 'When does it leave?', model: 'small' })
  expect(went).toHaveBeenCalledWith('/sessions/new', {})
})

it('puts a row on the screen for each thing once', () => {
  const own: Row[] = [{ key: 'session:a', kind: 'sessions', is: 'Session', icon: MessageSquare, title: 'Trip', score: 80, path: '/sessions/a' }]
  expect(together(own, answer([session('a', 'Trip')]), answer([session('a', 'Trip', { score: 95 })])).map((r) => [r.key, r.score])).toEqual([['session:a', 95]])
})

describe('a letter off', () => {
  const own: Row[] = [{ key: 'setting:x', kind: 'settings', is: 'Setting', icon: Settings, title: 'Trail colour', score: 30, near: ['trail'], path: '/settings/a/x' }]
  const trail = hit({ kind: 'chat', key: 'chat:1', title: 'Trail conditions', score: 37, near: ['Trail'] })
  const titles = (...of: Parameters<typeof together>) => together(...of).map((r) => r.title)
  it('waits until nothing is right, so that it does not come and go', () => {
    expect(titles(own, null, null)).toEqual([])
    expect(titles(own, answer([session('t', 'Train or ferry')]), null)).toEqual(['Train or ferry'])
    expect(titles(own, answer([trail]), null)).toEqual(['Trail colour', 'Trail conditions'])
    expect(titles(own, null, null, true)).toEqual(['Trail colour'])
  })
  it('is not shown beside what the window knows to be right', () => {
    expect(titles([{ ...own[0], key: 'setting:y', title: 'Train times', score: 90, near: undefined }], answer([trail]), null)).toEqual(['Train times'])
  })
})

describe('the box on the home screen', () => {
  const ask = () => screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Ask Demido' })
  const found = () => [...document.querySelectorAll('.me-home__found .found')].map((f) => f.querySelector('b')?.textContent)
  const write = (value: string) => act(async () => { ask().focus(); fireEvent.change(ask(), { target: { value } }); ask().setSelectionRange(value.length, value.length) })
  const press = (key: string, how: object = {}) => act(async () => { fireEvent.keyDown(document.activeElement!, { key, ...how }) })
  beforeEach(() => {
    setDraft(ASKED, '', '')
    useDesk.setState({ wins: [] })
    useTold.setState({}, true)
    showLauncher(false)
    core.reply('POST', /^\/sessions$/, () => LATER)
    render(<TooltipProvider><Home works box /></TooltipProvider>)
  })

  it('shows what is found by name, and Enter still asks', async () => {
    await write('lisbon')
    expect(found()).toEqual(['Trip to Lisbon', 'Search everything for “lisbon”'])
    await settle(60)
    expect(asked(true)).toEqual([])
    await press('Enter')
    await settle(5)
    expect(core.all('POST', /^\/sessions$/)).toHaveLength(1)
    expect(useDesk.getState().wins).toEqual([])
  })

  it('goes into what was found with the arrow down, and opens it', async () => {
    await write('lisbon')
    await press('ArrowDown')
    expect(document.activeElement?.textContent).toContain('Trip to Lisbon')
    await press('ArrowUp')
    expect(document.activeElement).toBe(ask())
    await press('ArrowDown')
    await act(async () => { fireEvent.click(document.activeElement!) })
    expect(useDesk.getState().wins.map((w) => w.path)).toEqual(['/sessions/a'])
    expect(draftOf(ASKED, '')).toBe('')
  })

  it('takes its words along to the whole search', async () => {
    await write('lisbon')
    await press('k', { ctrlKey: true })
    expect(useLauncher.getState()).toEqual({ shown: true, words: 'lisbon' })
  })

  it('finds nothing for a question or a longer text, which are for Demido', async () => {
    for (const words of ['Where is Lisbon?', 'lisbon\nand more', 'write a poem about lisbon for me']) {
      await write(words)
      expect(found(), words).toEqual([])
    }
  })
})

it('tells a window what is beside its address, also when it is there already', () => {
  useDesk.setState({ wins: [] })
  const id = open('/vault/v/Lisbon.md', { state: { line: 3 } })!
  expect(useTold.getState()[id]).toEqual({ path: '/vault/v/Lisbon.md', state: { line: 3 } })
  expect(open('/vault/v/Lisbon.md', { state: { line: 9 } })).toBe(id)
  expect(useTold.getState()[id]?.state).toEqual({ line: 9 })
})

describe('a list that the search leads to', () => {
  let to: NavigateFunction
  function Goes() { to = useNavigate(); return null }
  const at = (path: string, page: React.ReactNode) => render(<TooltipProvider><MemoryRouter initialEntries={[path]}><Goes /><Routes><Route path="/x/*" element={page} /></Routes></MemoryRouter></TooltipProvider>)
  const go = (path: string, state?: unknown) => act(async () => { await to(path, { state }) })

  it('is searched for the words of its address, and keeps what is typed until it is sent others', async () => {
    function List() { const [q, setQ] = useSearched(); return <input aria-label="Search" value={q} onChange={(e) => setQ(e.target.value)} /> }
    at('/x?q=two%20rooms', <List />)
    const typed = () => screen.getByRole<HTMLInputElement>('textbox').value
    expect(typed()).toBe('two rooms')
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'three' } })
    await go('/x/a')
    expect(typed()).toBe('three')
    await go('/x?q=four')
    expect(typed()).toBe('four')
    await go('/x/b', { asked: 1 })
    expect(typed(), 'a thing opened from the search is not hidden by an old one').toBe('')
  })

  it('is sent there once: a page loaded again and the way back do not search again, the same search does', async () => {
    let where = ''
    function At() { const l = useLocation(); where = l.pathname + l.search; return null }
    function List() { const [q, setQ] = useSearched('inside'); return <><At /><input aria-label="Search" value={q} onChange={(e) => setQ(e.target.value)} /></> }
    at('/x?q=four&inside=1&tab=2', <List />)
    const typed = () => screen.getByRole<HTMLInputElement>('textbox')
    expect([typed().value, where]).toEqual(['four', '/x?tab=2'])
    fireEvent.change(typed(), { target: { value: '' } })
    await go('/x/a')
    await act(async () => { await to(-1) })
    expect([typed().value, where]).toEqual(['', '/x?tab=2'])
    await go('/x?q=four')
    expect([typed().value, where]).toEqual(['four', '/x'])
  })
  const cards = async (path: string, Page: React.ComponentType) => { Element.prototype.scrollIntoView = () => {}; at(path, <Page />); await settle(20) }

  it('has every tab of the browser found by its page, its address and its session', async () => {
    vi.stubGlobal('WebSocket', class { static OPEN = 1; readyState = 0; send() {} close() {} })
    const tab = (id: string, title: string, address: string) => ({ id, title, address })
    core.reply('GET', /^\/browser$/, () => ({ kept: {} }))
    core.reply('GET', /^\/browser\/profiles$/, () => ({ profiles: [], default: 'mine' }))
    core.reply('GET', /^\/browser\/tabs$/, () => [
      { owner: 'person:mine', profile: 'mine', front: '1', tabs: [tab('1', 'Ferry times', 'https://boats.example/'), tab('2', '', 'about:blank')] },
      { owner: 'a', profile: 'mine', front: '3', tabs: [tab('3', 'Tram 28', 'https://city.example/'), tab('4', 'Weather', 'https://sky.example/')] },
    ])
    useBrowser.setState({ groups: null, profiles: null })
    await cards('/x', Browser)
    const tabs = () => [...document.querySelectorAll('.scr__side .d-items[aria-label="Found"] .d-row__title')].map((t) => t.textContent)
    const look = (words: string) => { fireEvent.change(screen.getByRole('searchbox', { name: 'Search tabs, bookmarks and history' }), { target: { value: words } }); return tabs() }
    expect(look('boats')).toEqual(['Ferry times'])
    expect(look('new tab')).toEqual(['New tab'])
    expect(look('lisbon'), 'all that its session has open').toEqual(['Tram 28', 'Weather'])
    expect(look('lisbon tram')).toEqual(['Tram 28'])
    expect(look('zebra')).toEqual([])
    fireEvent.click(screen.getByRole('button', { name: 'Show everything' }))
    expect(document.querySelector('.scr__side .d-items')!.getAttribute('aria-label')).toBe('Browsers')
    vi.unstubAllGlobals()
  })
})
