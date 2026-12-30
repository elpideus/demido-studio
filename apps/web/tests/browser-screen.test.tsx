/* The Browser screen: its keys and words, what it keeps, its tabs, its tools, a page that loads or does not, who has the
   browser, and what was done in it. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { newSessionsUse, useBrowser, type TabFacts } from '@/data/browser'
import { useReal } from '@/data/real-sessions'
import { useToasts } from '@/data/toasts'
import { Browser } from '@/features/browser'
import { byFolder, foldersOf, mostUsed, offers, pagesIn, useClosed, useKept, wasClosed, lastClosed, type Bookmark, type Visit } from '@/features/browser/kept'
import { actOf } from '@/features/browser/keys'
import { LogDialog, printPage, savePage } from '@/features/browser/page'
import { isAddress, readable, whyNot } from '@/features/browser/words'
import { LiveBrowser } from '@/features/sessions/live-browser'
import { TooltipProvider } from '@/ui'
import { FakeCore, Refusal, settle } from './fake-core'

/** The socket a live view is drawn over: what the window said to it is kept. */
class Page {
  static OPEN = 1
  static made: Page[] = []
  readyState = 0
  sent: Record<string, unknown>[] = []
  onopen: (() => void) | null = null
  onmessage: ((m: { data: string }) => void) | null = null
  onclose: (() => void) | null = null
  constructor(readonly url: string) { Page.made.push(this) }
  send(text: string) { this.sent.push(JSON.parse(text)) }
  close() { this.readyState = 3 }
  /** The newest live view: the core's news comes over a socket too. */
  static get now() { return Page.live.at(-1)! }
  static get news() { return Page.made.filter((p) => !p.url.endsWith('/live')).at(-1)! }
  static get live() { return Page.made.filter((p) => p.url.endsWith('/live')) }
}
const opens = () => act(async () => { Page.now.readyState = 1; Page.now.onopen?.() })
const says = (type: string, more: object = {}) => act(async () => { Page.now.onmessage?.({ data: JSON.stringify({ type, ...more }) }) })
const breaks = () => act(async () => { Page.now.readyState = 3; Page.now.onclose?.() })
/** What was sent of one kind, without its kind. */
const sent = (type: string) => Page.now.sent.filter((m) => m.type === type).map(({ type: _, ...rest }) => rest)

const tab = (id: string, title: string, address: string, more: Partial<TabFacts> = {}): TabFacts => ({ id, title, address, loading: false, to: null, failed: null, icon: null, pinned: false, waiting: false, asks: false, plays: false, muted: false, ...more })
const FERRY = tab('1', 'Ferry times', 'https://boats.example/times'), NEWS = tab('2', 'News', 'https://news.example/'), EMPTY = tab('3', '', 'about:blank')
const visit = (address: string, title: string, times = 1, at = Date.now()): Visit => ({ address, title, times, at })
const mark = (id: string, title: string, address: string | null, folder: string | null = null): Bookmark => ({ id, title, address, folder, icon: null, at: 1 })
/** What the core keeps, and the window has read of it. */
const kept: { visits: Visit[]; bookmarks: Bookmark[] } = { visits: [], bookmarks: [] }
const keeps = (what: Partial<typeof kept>) => { Object.assign(kept, { visits: [], bookmarks: [] }, what); useKept.setState({ ...kept, read: true }) }
const press = (key: string, more: object = {}) => fireEvent.keyDown(document.activeElement ?? document.body, { key, ...more })
const button = (name: string | RegExp) => screen.getByRole('button', { name })
const address = () => screen.getByRole('combobox', { name: 'Address' }) as HTMLInputElement
const said = () => useToasts.getState().toasts.map((t) => t.text).join(' | ')
const strip = () => screen.queryAllByRole('tab').map((t) => t.textContent)

let core: FakeCore
beforeEach(() => {
  core = new FakeCore()
  vi.stubGlobal('WebSocket', Page)
  Page.made = Page.made.filter((p) => !p.url.endsWith('/live'))
  keeps({})
  useClosed.setState({ list: [] })
  useToasts.setState({ toasts: [] })
  useBrowser.setState({ groups: null, profiles: null })
  useReal.setState({ list: [{ id: 'a', title: 'Lisbon trip' }] as never, open: {} })
  core.reply('GET', /^\/browser$/, () => ({ offered: true, kept: { version: '150', path: '/x', size: 1, checked: 'size' }, downloading: null, running: true, pages: [], through: 0, refused: 0 }))
  core.reply('GET', /^\/browser\/profiles$/, () => ({ profiles: [{ id: 'mine', name: 'Mine', private: false }, { id: 'work', name: 'Work', private: false }, { id: 'private', name: 'Private', private: true }], default: 'mine' }))
  core.reply('GET', /^\/browser\/tabs$/, () => [{ owner: 'person:mine', profile: 'mine', front: '1', tabs: [FERRY, NEWS] }, { owner: 'a', profile: 'work', front: '9', tabs: [tab('9', 'Tram 28', 'https://city.example/')] }])
  core.reply('GET', /^\/browser\/downloads/, () => [])
  core.reply('GET', /^\/browser\/bookmarks$/, () => [...kept.bookmarks])
  core.reply('GET', /^\/browser\/history\?/, () => [...kept.visits])
  core.reply('POST', /^\/browser\/bookmarks$/, (b) => { const { title, address = null, folder = null } = b as Partial<Bookmark>; const made = mark(`m${kept.bookmarks.length}`, title!, address, folder); kept.bookmarks = [...kept.bookmarks, made]; return made })
  core.reply('PATCH', /^\/browser\/bookmarks\//, () => kept.bookmarks[0])
  core.reply('DELETE', /^\/browser\/bookmarks\//, () => { kept.bookmarks = []; return true })
  core.reply('DELETE', /^\/browser\/history\?/, () => { kept.visits = []; return 1 })
  core.reply('GET', /^\/sessions\/a\/browser\/profile$/, () => ({ profile: 'work' }))
  core.reply('GET', /^\/sessions\/a$/, () => ({ session: { id: 'a', title: 'Lisbon trip' }, messages: [], answering: false }))
  core.reply('GET', /^\/(local-)?models|^\/providers/, () => [])
})

const at = async (path = '/browser') => {
  render(<TooltipProvider><MemoryRouter initialEntries={[path]}><Routes><Route path="/browser" element={<Browser />} /><Route path="*" element={<p>elsewhere</p>} /></Routes></MemoryRouter></TooltipProvider>)
  await settle(10)
}
/** The person's own tabs, connected. */
const shown = async (tabs = [FERRY, NEWS], front = tabs[0]?.id ?? null) => { await at(); await opens(); await says('tabs', { tabs, front }); await settle() }

describe('the keys of a browser', () => {
  const key = (key: string, more = {}) => actOf({ key, code: '', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...more })
  const ctrl = { ctrlKey: true }, shift = { shiftKey: true }
  it('mean what they mean in every browser', () => {
    expect(['t', 'w', 'l', 'r', 'f', 'd', '0', '9', 'Tab'].map((k) => key(k, ctrl))).toEqual(['new', 'close', 'address', 'reload', 'find', 'bookmark', 'as-made', 'tab-last', 'tab-next'])
    expect([key('T', { ...ctrl, ...shift }), key('Tab', { ...ctrl, ...shift }), key('3', ctrl), key('ArrowLeft', { altKey: true }), key('F5'), key('Escape')]).toEqual(['reopen', 'tab-before', 'tab-3', 'back', 'reload', 'stop'])
    expect(key('&', { ...ctrl, code: 'Digit1' }), 'a keyboard that writes figures with Shift').toBe('tab-1')
  })
  it('leave the page and the desktop theirs', () => {
    expect([key('t'), key('k', ctrl), key('j', ctrl), key(',', ctrl), key('E', { ...ctrl, ...shift }), key('ArrowLeft'), key('q', { ctrlKey: true, altKey: true }), key('a', ctrl)]).toEqual(Array(8).fill(null))
  })
})

describe('words', () => {
  it('show an address as a person reads it, and hide nothing in it', () => {
    expect(['https://www.boats.example/', 'http://boats.example/a%20b', 'https://ja.example/%E6%9D%B1%E4%BA%AC', 'about:blank'].map(readable)).toEqual(['boats.example', 'boats.example/a%20b', 'ja.example/東京', ''])
  })
  it('know an address from words to search for', () => {
    expect(['boats.example', 'https://x', 'localhost:3000', 'ferry times', 'ferry', 'what is 3.5 kg'].map(isAddress)).toEqual([true, true, true, false, false, false])
  })
  it('say why a page did not open without a name from inside', () => {
    for (const code of ['NAME_NOT_RESOLVED', 'CONNECTION_REFUSED', 'CERT_DATE_INVALID', 'TOO_MANY_REDIRECTS', 'SOMETHING_NEW']) {
      const { title, text } = whyNot(`the page could not be opened (net::ERR_${code})`, 'https://boats.example/')
      expect(`${title} ${text}`).not.toMatch(/ERR_|net::|undefined/)
    }
    expect(whyNot('the site did not answer in time', 'https://boats.example/').title).toBe('boats.example did not answer')
  })
})

describe('what is kept', () => {
  it('of a window from before the core kept it is handed over once, and let go of only when the core has it', async () => {
    const old = [{ address: 'https://a.example/x', title: 'X', at: 5, times: 2 }]
    localStorage.setItem('demido.browser.visited', JSON.stringify(old))
    localStorage.setItem('demido.browser.bookmarks', JSON.stringify([{ address: 'https://b.example/', title: 'B' }, 'nonsense']))
    const starts = async () => { vi.resetModules(); (await import('@/features/browser/kept')).watchKept(); await settle(10) }
    await starts()
    expect(localStorage.getItem('demido.browser.visited'), 'the core did not take it').not.toBeNull()
    core.reply('POST', /^\/browser\/taken-over$/, () => ({ bookmarks: 1, visits: 1 }))
    await starts()
    expect(core.last('POST', /taken-over/).body).toEqual({ visits: old, bookmarks: [{ address: 'https://b.example/', title: 'B' }] })
    expect([localStorage.getItem('demido.browser.visited'), localStorage.getItem('demido.browser.bookmarks')]).toEqual([null, null])
    const asked = core.all('POST', /taken-over/).length
    await starts()
    expect(core.all('POST', /taken-over/)).toHaveLength(asked)
  })
  it('in folders is gone through as it lies, and a folder is not offered itself to go into', () => {
    const all = byFolder([mark('t', 'Travel', null), mark('a', 'A', 'https://a.example/', 't'), mark('b', 'Boats', null, 't'), mark('c', 'C', 'https://c.example/', 'b'), mark('w', 'Work', null)])
    expect(pagesIn(all, 't').map((p) => p.title)).toEqual(['A', 'C'])
    expect(foldersOf(all).map((f) => f.path)).toEqual(['Travel', 'Travel / Boats', 'Work'])
    expect(foldersOf(all, 't').map((f) => f.path)).toEqual(['Work'])
  })
  it('knows the sites used most, each by its page used most, and no search among them', () => {
    const list = [visit('https://a.example/1', 'A1', 2), visit('https://a.example/2', 'A2', 5), visit('https://b.example/', 'B', 4), visit('https://once.example/', 'Once'), visit('https://duckduckgo.com/?q=x', 'x', 9)]
    expect(mostUsed(list, 8).map((v) => v.title)).toEqual(['A2', 'B'])
  })
  it('offers each page once: the tab that is open before the bookmark and the visit', () => {
    keeps({ visits: [visit(FERRY.address, FERRY.title, 9), visit('https://boats.example/prices', 'Boat prices')], bookmarks: [mark('f', FERRY.title, FERRY.address), mark('d', 'Boats', null)] })
    expect(offers('boats', [FERRY, NEWS]).map((o) => [o.kind, o.title])).toEqual([['tab', 'Ferry times'], ['visit', 'Boat prices']])
  })
  it('reopens the tab closed last in the same browser, and none of Private', () => {
    wasClosed('person:mine', FERRY); wasClosed('person:work', NEWS); wasClosed('person:private', NEWS)
    expect([lastClosed('person:mine'), lastClosed('person:mine'), lastClosed('person:private')]).toEqual([FERRY.address, null, null])
  })
})

describe('the tabs', () => {
  it('are on top, and are gone through, closed and opened with the keyboard', async () => {
    await shown()
    expect(strip()).toEqual(['Ferry times', 'News'])
    const first = screen.getByRole('tab', { selected: true })
    first.focus()
    fireEvent.keyDown(first, { key: 'ArrowRight' })
    expect(sent('activate')).toEqual([{ id: '2' }])
    expect(document.activeElement?.textContent).toBe('News')
    press('w', { ctrlKey: true })
    expect(sent('closeTab')).toEqual([{ id: '2' }])
    press('t', { ctrlKey: true })
    expect(sent('newTab')).toEqual([{}])
    press('T', { ctrlKey: true, shiftKey: true })
    expect(sent('newTab'), 'it is not closed yet: its page may ask first').toHaveLength(1)
    await says('tabs', { tabs: [FERRY], front: '1' })
    press('T', { ctrlKey: true, shiftKey: true })
    expect(sent('newTab').at(-1)).toEqual({ address: NEWS.address })
  })
  it('have the picture of their site, are pinned, and are moved with the mouse and the keyboard', async () => {
    const PINNED = tab('4', 'Mail', 'https://mail.example/', { pinned: true, icon: 'abc' }), LAST = tab('5', 'Trams', 'https://trams.example/')
    await shown([PINNED, FERRY, NEWS, LAST], '1')
    const pinned = screen.getByRole('tab', { name: 'Mail, pinned' })
    expect(pinned.querySelector('img')!.getAttribute('src')).toBe('/api/v1/browser/icons/abc')
    expect(within(pinned.parentElement!).queryByRole('button', { name: /^Close/ }), 'it is not closed by a slip').toBeNull()
    fireEvent.error(pinned.querySelector('img')!)
    expect(pinned.querySelector('img')).toBeNull()
    const row = (name: string | RegExp) => screen.getByRole('tab', { name }).parentElement!, dataTransfer = { setData: () => {}, dropEffect: '', effectAllowed: '' }
    fireEvent.dragStart(row(/Ferry/), { dataTransfer }); fireEvent.dragOver(row(/News/), { dataTransfer, clientX: 5 }); fireEvent.drop(row(/News/), { dataTransfer })
    expect(sent('move')).toEqual([{ id: '1', before: '5' }])
    fireEvent.dragStart(row(/Ferry/), { dataTransfer }); fireEvent.dragOver(row('Mail, pinned'), { dataTransfer }); fireEvent.drop(row('Mail, pinned'), { dataTransfer })
    expect(sent('move'), 'not among those that are pinned').toHaveLength(1)
    fireEvent.keyDown(screen.getByRole('tab', { selected: true }), { key: 'ArrowRight', ctrlKey: true, shiftKey: true })
    expect(sent('move').at(-1)).toEqual({ id: '1', before: '5' })
    fireEvent.keyDown(screen.getByRole('tab', { selected: true }), { key: 'ArrowLeft', ctrlKey: true, shiftKey: true })
    expect(sent('move'), 'nor past them').toHaveLength(2)
    fireEvent.contextMenu(screen.getByRole('tab', { name: /News/ }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Pin' }))
    expect(sent('pin')).toEqual([{ id: '2', on: true }])
  })
  it('close with the middle button, and have the rest in a menu', async () => {
    await shown()
    fireEvent(screen.getByRole('tab', { name: /News/ }), new MouseEvent('auxclick', { button: 1, bubbles: true }))
    expect(sent('closeTab')).toEqual([{ id: '2' }])
    fireEvent.contextMenu(screen.getByRole('tab', { name: /Ferry/ }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Close the others' }))
    expect(sent('closeTab').at(-1)).toEqual({ id: '2' })
  })
})

describe('the address box', () => {
  it('says where the page is, and takes all of it to be typed over', async () => {
    await shown()
    expect(address().value).toBe('boats.example/times')
    fireEvent.mouseDown(address())
    expect(document.activeElement).toBe(address())
    expect([address().value, address().selectionStart, address().selectionEnd]).toEqual([FERRY.address, 0, FERRY.address.length])
    press('Escape')
    expect(address().value).toBe('boats.example/times')
  })
  it('searches for what is typed, and offers what is open and where the person was', async () => {
    keeps({ visits: [visit('https://news.example/sport', 'Sport')] })
    await shown()
    press('l', { ctrlKey: true })
    fireEvent.change(address(), { target: { value: 'news' } })
    const options = () => screen.getAllByRole('option').map((o) => o.textContent)
    expect(options()[0]).toBe('newsSearch the web')
    expect(options()[1]).toMatch(/^News.*Open now$/)
    expect(options()[2]).toMatch(/^Sport/)
    press('ArrowDown'); press('Enter')
    expect(sent('activate'), 'a tab that is open is gone to').toEqual([{ id: '2' }])
    press('l', { ctrlKey: true })
    fireEvent.change(address(), { target: { value: 'ferry to capri' } })
    press('Enter')
    expect(sent('go')).toEqual([{ address: 'ferry to capri' }])
  })
  it('opens a new tab with Alt and Enter', async () => {
    await shown()
    press('l', { ctrlKey: true })
    fireEvent.change(address(), { target: { value: 'x.example' } })
    press('Enter', { altKey: true })
    expect([sent('go'), sent('newTab')]).toEqual([[], [{ address: 'x.example' }]])
  })
})

describe('a page', () => {
  const goTo = async (where: string) => { press('l', { ctrlKey: true }); fireEvent.change(address(), { target: { value: where } }); press('Enter'); await settle() }
  it('is said to load while the core says so, and can be stopped', async () => {
    await shown()
    await goTo('slow.example')
    await says('tabs', { tabs: [tab('1', 'Ferry times', FERRY.address, { loading: true, to: 'https://slow.example/' }), NEWS], front: '1' })
    expect(screen.getByRole('progressbar', { name: 'The page is loading' })).toBeTruthy()
    expect(address().value, 'where the person sent it').toBe('slow.example')
    press('Escape')
    expect(sent('stop')).toHaveLength(1)
    await says('tabs', { tabs: [FERRY, NEWS], front: '1' })
    expect(screen.queryByRole('progressbar')).toBeNull()
    expect(address().value).toBe('boats.example/times')
    // A link pressed in the page itself, and in a tab that is not in front.
    await says('tabs', { tabs: [{ ...FERRY, loading: true }, { ...NEWS, loading: true }], front: '1' })
    expect([button('Stop'), ...document.querySelectorAll('[role="tab"] .d-glyph')]).toHaveLength(3)
    fireEvent.click(button('Stop'))
    await says('tabs', { tabs: [FERRY, NEWS], front: '1' })
    fireEvent.click(button('Reload'))
    fireEvent.click(button('Reload'), { shiftKey: true })
    expect(sent('reload')).toEqual([{}, { fresh: true }])
  })
  it('that did not open says why, and is tried again where it was going', async () => {
    await shown([EMPTY])
    await goTo('gone.example')
    await says('tabs', { tabs: [tab('3', '', 'chrome-error://chromewebdata/', { failed: { address: 'https://gone.example/', said: 'net::ERR_NAME_NOT_RESOLVED' } })], front: '3' })
    const cover = screen.getByRole('alert')
    expect(cover.textContent).toMatch(/could not be reached/)
    expect(cover.textContent).not.toMatch(/ERR_/)
    expect(address().value, 'to be put right').toBe('gone.example')
    expect(strip()).toEqual(['gone.example'])
    fireEvent.click(within(cover).getByRole('button', { name: 'Try again' }))
    expect(sent('go')).toEqual([{ address: 'gone.example' }, { address: 'https://gone.example/' }])
    await says('tabs', { tabs: [tab('3', 'Here', 'https://gone.example/')], front: '3' })
    expect([screen.queryByRole('alert'), screen.queryByRole('progressbar')]).toEqual([null, null])
  })
  it('stays where it is when an address is refused', async () => {
    await shown()
    await goTo('192.168.1.1')
    await says('problem', { message: 'Demido’s browser does not go there', address: '192.168.1.1' })
    expect(screen.queryByRole('alert')).toBeNull()
    expect(said()).toMatch(/not opened here/)
    expect(address().value).toBe('boats.example/times')
  })
  it('that asks something is answered over itself, by its site’s name, and not by what is typed or pressed as it comes', async () => {
    const box = (more: object) => ({ id: 1, kind: 'confirm', site: 'boats.example', inside: false, said: 'Cancel the ferry?', written: '', again: false, ...more })
    const clock = vi.spyOn(Date, 'now').mockReturnValue(1_000_000)
    try {
      await shown()
      screen.getByRole('textbox', { name: 'Type into the page' }).focus()
      await says('box', { box: box({}) })
      const it = screen.getByRole('alertdialog', { name: 'boats.example asks' })
      expect(it.textContent).toMatch(/Cancel the ferry\?/)
      fireEvent.click(within(it).getByRole('button', { name: 'OK' }))
      expect(sent('answer'), 'the press was meant for the page').toEqual([])
      clock.mockReturnValue(1_000_600)
      press('Enter')
      expect(sent('answer'), 'nor is there a yes by the keyboard alone').toEqual([])
      press('w', { ctrlKey: true })
      expect(sent('closeTab'), 'its keys are its own').toEqual([])
      press('Escape')
      expect(sent('answer')).toEqual([{ id: 1, yes: false, text: '', noMore: false }])
      expect(screen.queryByRole('alertdialog')).toBeNull()
      await says('box', { box: box({ id: 2, kind: 'prompt', said: 'Your name?', written: 'Sam', again: true, inside: true, site: 'ads.example' }) })
      clock.mockReturnValue(1_002_000)
      expect(screen.getByText(/not of the site at the top/)).toBeTruthy()
      fireEvent.click(screen.getByRole('checkbox', { name: 'No more boxes from this page' }))
      fireEvent.change(screen.getByRole('textbox', { name: 'Your answer' }), { target: { value: 'Ann' } })
      press('Enter')
      expect(sent('answer').at(-1)).toEqual({ id: 2, yes: true, text: 'Ann', noMore: true })
      await says('box', { box: box({ id: 3, kind: 'beforeunload', said: 'YOU HAVE WON' }) })
      expect(screen.getByRole('alertdialog', { name: 'Leave this page?' }).textContent, 'its own words are not shown').not.toMatch(/WON/)
      await says('box', { box: null })
      expect(screen.queryByRole('alertdialog')).toBeNull()
    } finally { clock.mockRestore() }
  })
  it('asks for a file for as long as the core says so, and for a window of its own', async () => {
    await shown()
    await says('files', { mode: 'selectSingle' })
    expect(screen.getByText(/asks for a file/)).toBeTruthy()
    await says('files', { mode: null })
    expect(screen.queryByText(/asks for a file/)).toBeNull()
    await says('notOpened', { address: 'https://ads.example/win' })
    expect(screen.getByText(/wants to open another one, at ads.example/)).toBeTruthy()
    fireEvent.click(button('Do not'))
    expect(sent('openOther')).toEqual([{ yes: false }])
    expect(screen.queryByText(/ads.example/)).toBeNull()
  })
  it('goes back and forward only where there is somewhere to go', async () => {
    await shown()
    await says('history', { entries: [{ id: 1, title: '', address: 'about:blank' }, { id: 2, title: 'Boats', address: 'https://boats.example/' }, { id: 3, title: 'Ferry times', address: FERRY.address }], at: 2 })
    expect((button('Forward') as HTMLButtonElement).disabled).toBe(true)
    press('ArrowLeft', { altKey: true })
    expect(sent('back')).toHaveLength(1)
    await says('history', { entries: [{ id: 1, title: '', address: 'about:blank' }, { id: 2, title: 'Boats', address: 'https://boats.example/' }], at: 1 })
    expect((button('Back') as HTMLButtonElement).disabled, 'the empty page a tab starts on is no page').toBe(true)
  })
  it('is searched with Ctrl+F, from the page too', async () => {
    await shown()
    const keys = screen.getByRole('textbox', { name: 'Type into the page' })
    keys.focus()
    press('f', { ctrlKey: true })
    expect(sent('key'), 'the page does not hear it').toEqual([])
    fireEvent.change(screen.getByRole('textbox', { name: 'Find in the page' }), { target: { value: 'capri' } })
    await says('found', { count: 3, at: 1 })
    expect(screen.getByText('1 of 3')).toBeTruthy()
    press('Enter', { shiftKey: true })
    expect(sent('find').at(-1)).toEqual({ text: 'capri', back: true })
    press('Escape')
    expect(sent('find').at(-1)).toEqual({ text: '' })
    press('a')
    expect(sent('key')).toMatchObject([{ event: 'keyDown', text: 'a' }])
  })
  it('with the keyboard leaves the keys that are Demido\'s own to the desktop', async () => {
    await shown()
    screen.getByRole('textbox', { name: 'Type into the page' }).focus()
    const heard: string[] = [], hears = (e: KeyboardEvent) => { if (!e.defaultPrevented) heard.push(e.key) }
    window.addEventListener('keydown', hears)
    try {
      for (const [key, more] of [['k', {}], ['j', {}], [',', {}], ['E', { shiftKey: true }], ['ArrowLeft', { altKey: true }], ['d', { altKey: true }]] as const) press(key, { ctrlKey: true, ...more })
      expect(heard).toEqual(['k', 'j', ',', 'E', 'ArrowLeft', 'd'])
      expect(sent('key')).toEqual([])
      // AltGr is said as Ctrl and Alt, and what it writes is the page's.
      press('p', { ctrlKey: true, altKey: true, modifierAltGraph: true })
      press('m', { ctrlKey: true })
      expect(sent('key').map((k) => (k as { key: string }).key)).toEqual(['p', 'm'])
      expect(heard).toHaveLength(6)
    } finally { window.removeEventListener('keydown', hears) }
  })
  it('that stopped with its browser is opened again', async () => {
    await shown()
    await breaks()
    fireEvent.click(button('Open it again'))
    expect(Page.live).toHaveLength(2)
  })
})

describe('the tools', () => {
  it('ask about the page at the right, and the question goes with its panel', async () => {
    await shown()
    fireEvent.click(button('Ask about this page')); await settle()
    expect(screen.getByRole('complementary', { name: 'Ask about this page' }).textContent).toMatch(/model to ask/)
    fireEvent.click(screen.getByRole('button', { name: 'Ask about this page', expanded: true })); await settle()
    expect(screen.queryByRole('complementary')).toBeNull()
    expect(button('Ask about this page').getAttribute('aria-pressed')).toBe('false')
  })
  it('show a download by itself, and let it be saved and forgotten', async () => {
    await shown()
    const file = (more: object) => ({ id: 'd', owner: 'person:mine', name: 'times.pdf', address: 'https://boats.example/times.pdf', received: 50, total: 200, state: 'downloading', why: null, at: 1, ...more })
    core.reply('DELETE', /^\/browser\/downloads\/d$/, () => true)
    const news = (more: object) => act(async () => { Page.news.onmessage?.({ data: JSON.stringify({ seq: 0, id: '', at: 0, kind: 'browser.page_download', subject: 'person:mine', data: { download: file(more) } }) }) })
    await news({})
    const sheet = screen.getByRole('dialog', { name: 'Downloads' })
    expect(sheet.textContent).toMatch(/25% of 200 B/)
    await news({ state: 'done', received: 200 })
    expect(within(sheet).getByRole('link', { name: 'Save' }).getAttribute('href')).toBe('/api/v1/browser/downloads/d/file')
    fireEvent.click(within(sheet).getByRole('button', { name: 'Forget times.pdf' })); await settle(5)
    expect(screen.queryByRole('button', { name: 'Downloads' })?.closest('.br-tools') ?? null).toBeNull()
  })
  it('ask about the many downloads a page began, and take the one that was stopped off the list as it begins again', async () => {
    await shown()
    const file = (n: number, more: object = {}) => ({ id: `d${n}`, owner: 'person:mine', name: `part-${n}.zip`, address: `https://boats.example/part-${n}.zip`, received: 0, total: 0, state: 'stopped', why: 'its page began many at once', at: n, many: true, saved: false, ...more })
    const news = (data: object, kind = 'browser.page_download') => act(async () => { Page.news.onmessage?.({ data: JSON.stringify({ seq: 0, id: '', at: 0, kind, subject: 'person:mine', data }) }) })
    for (const n of [1, 2, 3]) await news({ download: file(n), instead_of: null })
    const sheet = () => screen.getByRole('dialog', { name: 'Downloads' })
    expect(sheet().textContent).toMatch(/boats\.example began many downloads at once\. 3 files were stopped: part-1\.zip, part-2\.zip and 1 more\./)
    expect(within(sheet()).queryByRole('list')).toBeNull()
    core.reply('POST', /^\/browser\/places\/person%3Amine\/downloads$/, () => 3)
    fireEvent.click(within(sheet()).getByRole('button', { name: 'Download them' })); await settle(5)
    expect(core.last('POST', /downloads$/).body).toEqual({ yes: true })
    await news({ download: file(9, { name: 'part-1.zip', state: 'done', why: null, many: false, received: 5 }), instead_of: 'd1' })
    for (const n of [2, 3]) await news({ download: file(n, { many: false }), instead_of: null })
    expect(within(sheet()).getAllByRole('listitem').map((r) => r.textContent)).toEqual(['part-1.zip5 B · boats.exampleSave', 'part-3.zipStopped: its page began many at once · boats.example', 'part-2.zipStopped: its page began many at once · boats.example'])
    // Private, closed: its list is gone with it.
    await news({}, 'browser.downloads_gone')
    expect(screen.queryByRole('dialog', { name: 'Downloads' })).toBeNull()
  })
  it('ask before Private is closed with a file that was not saved', async () => {
    const file = { id: 'd', owner: 'person:private', name: 'letter.pdf', address: 'https://boats.example/letter.pdf', received: 5, total: 5, state: 'done', why: null, at: 1, many: false, saved: false }
    let files = [file]
    core.reply('GET', /^\/browser\/downloads/, () => files)
    await at('/browser?place=person:private'); await opens(); await says('tabs', { tabs: [FERRY], front: '1' }); await settle()
    const close = async () => { fireEvent.click(button('Close Ferry times')); await settle(5) }
    await close()
    expect(screen.getByRole('dialog', { name: 'Close Private?' }).textContent).toContain('letter.pdf was downloaded here and not saved. Closing the last tab deletes it.')
    fireEvent.click(button('Keep it open')); await settle(5)
    expect(sent('closeTab')).toEqual([])
    await close(); fireEvent.click(button('Close and delete')); await settle(5)
    expect(sent('closeTab')).toEqual([{ id: '1' }])
    // Saved, or with another tab still there, it is closed at once.
    files = [{ ...file, saved: true }]
    await close()
    expect(sent('closeTab')).toHaveLength(2)
    expect(screen.queryByRole('dialog', { name: 'Close Private?' })).toBeNull()
  })
  it('change the sign-ins of a session, and go to another browser of the person', async () => {
    core.reply('PUT', /^\/sessions\/a\/browser\/profile$/, (body) => body)
    await at('/browser?place=a'); await opens(); await says('tabs', { tabs: [tab('9', 'Tram 28', 'https://city.example/')], front: '9' })
    fireEvent.click(button('Sign-ins: Work'))
    fireEvent.click(await screen.findByRole('menuitemradio', { name: /Private/ }).catch(() => screen.getByRole('menuitemcheckbox', { name: /Private/ }))); await settle(5)
    expect(core.last('PUT', /profile$/).body).toEqual({ profile: 'private' })
    expect(button('Sign-ins: Private')).toBeTruthy()
  })
})

describe('a new tab', () => {
  it('has a search box, what is used most, bookmarks, and what the person was on', async () => {
    keeps({ visits: [visit('https://b.example/', 'Often', 6), visit('https://c.example/', 'Just now')], bookmarks: [mark('f', 'Folder', null), mark('d', 'Kept', 'https://d.example/', 'f')] })
    await shown([EMPTY])
    expect(document.activeElement, 'to be typed in at once').toBe(screen.getByRole('combobox', { name: 'Search or go to' }))
    const part = (name: string) => screen.getByRole('heading', { name }).closest('section')!.textContent
    expect([part('Most used'), part('Bookmarks'), part('What you were on')]).toEqual([expect.stringContaining('Often'), expect.stringContaining('Kept'), expect.stringContaining('Just now')])
    fireEvent.click(screen.getByRole('button', { name: /Just now/ }))
    expect(sent('go')).toEqual([{ address: 'https://c.example/' }])
  })
  it('tells nothing of the person in Private', async () => {
    keeps({ visits: [visit('https://b.example/', 'Often', 6)] })
    localStorage.setItem('demido.browser.owner', 'person:private')
    await shown([EMPTY])
    expect(screen.queryByText('Often')).toBeNull()
    expect(screen.getByText(/nothing of yours is in these tabs/)).toBeTruthy()
  })
})

describe('at the left', () => {
  it('stand the browsers there are, and a press shows one', async () => {
    await at()
    const side = screen.getByRole('navigation', { name: 'Browsers and bookmarks' })
    expect(within(side).getByRole('button', { name: /Mine/ }).getAttribute('aria-current')).toBe('page')
    fireEvent.click(within(side).getByRole('button', { name: /^Lisbon trip/ })); await settle(5)
    expect(Page.now.url).toMatch(/places\/a\/live$/)
    fireEvent.click(within(side).getByRole('button', { name: /^Work/ })); await settle(5)
    expect(decodeURIComponent(Page.now.url)).toMatch(/person:work\/live$/)
  })
  it('a bookmark is kept with Ctrl+D, opened in the tab in front, and taken off again', async () => {
    await shown()
    press('d', { ctrlKey: true }); await settle(5)
    expect(core.last('POST', /bookmarks$/).body).toEqual({ address: FERRY.address, title: 'Ferry times' })
    const side = screen.getByRole('navigation', { name: 'Browsers and bookmarks' })
    fireEvent.click(within(side).getByRole('button', { name: 'Ferry times' }))
    expect(sent('go')).toEqual([{ address: FERRY.address }])
    press('d', { ctrlKey: true }); await settle(5)
    expect(core.last('DELETE', /bookmarks/).path).toBe('/browser/bookmarks/m0')
    expect(useKept.getState().bookmarks).toEqual([])
  })
  it('bookmarks lie in folders, which open, are moved into, and are deleted only after a question', async () => {
    keeps({ bookmarks: [mark('t', 'Travel', null), mark('a', 'Ann', 'https://ann.example/', 't'), mark('b', 'Bus', 'https://bus.example/')] })
    await at()
    expect(screen.queryByRole('button', { name: 'Ann' }), 'shut at first').toBeNull()
    fireEvent.click(button(/^Travel/))
    expect(button('Ann')).toBeTruthy()
    const row = (name: string | RegExp) => button(name).closest('.br-mark')!, dataTransfer = { setData: () => {}, dropEffect: '', effectAllowed: '' }
    row(/^Travel/).getBoundingClientRect = () => ({ top: 0, height: 30 }) as DOMRect
    fireEvent.dragStart(row('Bus'), { dataTransfer })
    fireEvent(row(/^Travel/), Object.assign(new MouseEvent('dragover', { bubbles: true, cancelable: true, clientY: 15 }), { dataTransfer }))
    fireEvent.drop(row(/^Travel/), { dataTransfer }); await settle(5)
    expect(core.last('PATCH', /bookmarks\/b$/).body).toEqual({ folder: 't' })
    fireEvent.contextMenu(button(/^Travel/))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete the folder…' }))
    expect((await screen.findByRole('dialog')).textContent).toMatch(/The bookmark in it goes with it/)
    expect(core.all('DELETE', /bookmarks/)).toHaveLength(0)
    fireEvent.click(button('Delete the folder')); await settle(5)
    expect(core.last('DELETE', /bookmarks/).path).toBe('/browser/bookmarks/t')
  })
  it('a page named in a link opens by itself only when it is one of theirs', async () => {
    keeps({ bookmarks: [mark('a', 'Ann', 'https://ann.example/')] })
    core.reply('POST', /tabs$/, () => true)
    await at('/browser?open=https%3A%2F%2Fann.example%2F')
    expect(core.last('POST', /tabs$/)).toMatchObject({ path: '/browser/places/person%3Amine/tabs', body: { address: 'https://ann.example/' } })
  })
  it('and any other is asked about first', async () => {
    core.reply('POST', /tabs$/, () => true)
    await at('/browser?open=https%3A%2F%2Fbank.example%2Fpay')
    expect(core.all('POST', /tabs$/)).toHaveLength(0)
    expect(screen.getByRole('dialog', { name: 'Open bank.example here?' }).textContent).toMatch(/bank.example\/pay/)
    fireEvent.click(button('Open it')); await settle(5)
    expect(core.last('POST', /tabs$/).body).toEqual({ address: 'https://bank.example/pay' })
  })
  it('history opens in a new tab of the person’s own, and is forgotten after a question', async () => {
    keeps({ visits: [visit('https://b.example/', 'Once there')] })
    core.reply('POST', /tabs$/, () => true)
    await at('/browser?place=a')
    fireEvent.click(button('History')); await settle()
    fireEvent.click(button(/^Once there/)); await settle(5)
    expect(core.last('POST', /tabs$/)).toMatchObject({ path: '/browser/places/person%3Amine/tabs', body: { address: 'https://b.example/' } })
    fireEvent.click(button('History')); await settle()
    fireEvent.click(button('Forget…'))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'All of it…' }))
    expect(useKept.getState().visits).toHaveLength(1)
    fireEvent.click(await screen.findByRole('button', { name: 'Forget them all' })); await settle(5)
    expect(core.last('DELETE', /history/).path).toBe('/browser/history?all=true')
    expect(useKept.getState().visits).toHaveLength(0)
  })
})

describe('a session’s browser', () => {
  const step = (tool: string, args: object, more = {}) => ({ tool, args, result: null, state: 'done', took_ms: 5, ...more })
  const LONG = `https://city.example/${'very-long-path/'.repeat(20)}`
  beforeEach(() => {
    core.reply('GET', /^\/sessions\/a$/, () => ({ session: { id: 'a', title: 'Lisbon trip' }, messages: [
      { id: 'm1', role: 'assistant', seq: 1, content: '', state: 'done', created_at: Date.now(), steps: [step('open_page', { url: LONG }, { page: { address: LONG, title: 'Tram 28' } }), step('read_file', { path: 'x' }), step('mcp__demido__press', { number: 4 }, { state: 'failed', result: 'It is gone.' })] },
    ], answering: false }))
  })
  it('says who has it, and is taken over and given back', async () => {
    await at('/browser?place=a'); await opens()
    await says('tabs', { tabs: [tab('9', 'Tram 28', 'https://city.example/')], front: '9' })
    await says('turn', { turn: { held: false, acting: 'type_text', waiting: false } })
    expect(screen.getByText('Demido is typing')).toBeTruthy()
    fireEvent.click(button('Take over'))
    expect(sent('hold')).toEqual([{ on: true }])
    await says('turn', { turn: { held: true, acting: null, waiting: true } })
    expect(screen.getByText(/Demido is waiting for it/)).toBeTruthy()
    fireEvent.click(button('Give it back'))
    expect(sent('hold').at(-1)).toEqual({ on: false })
  })
  it('has what was done in it at the right, the last first, and nothing else that was done', async () => {
    await at('/browser?place=a'); await settle(10)
    const panel = screen.getByRole('complementary', { name: 'What was done here' })
    const lines = within(panel).getAllByRole('button', { expanded: false }).filter((b) => b.closest('li'))
    expect(lines).toHaveLength(2)
    expect(lines[1]!.textContent).toMatch(/^Opened/)
    fireEvent.click(lines[0]!)
    expect(within(panel).getByText('It is gone.')).toBeTruthy()
  })
  it('is the same beside its conversation, and goes back to where Demido was when it comes up empty', async () => {
    const onClose = vi.fn()
    render(<TooltipProvider><MemoryRouter><LiveBrowser session="a" wide={false} onWide={() => {}} onClose={onClose} resume="https://city.example/" /></MemoryRouter></TooltipProvider>)
    await settle(5); await opens()
    await says('tabs', { tabs: [EMPTY], front: '3' })
    expect(sent('go')).toEqual([{ address: 'https://city.example/' }])
    await says('tabs', { tabs: [tab('3', 'City', 'https://city.example/')], front: '3' })
    expect(screen.getByRole('toolbar', { name: 'Marks' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Ask about this page' }), 'the conversation is beside it').toBeNull()
    await says('wants', { hosts: ['cdn.example'] })
    fireEvent.click(button('Do not'))
    expect(sent('mayLoad')).toEqual([{ hosts: ['cdn.example'], yes: false }])
    fireEvent.click(button('Close'))
    expect(onClose).toHaveBeenCalled()
  })
})

describe('sound', () => {
  const PLAYS = { ...FERRY, plays: true }
  it('of a tab is shown on it, and muted there', async () => {
    await shown([PLAYS, NEWS])
    await says('sound', { sound: 'on' })
    expect(screen.queryByRole('button', { name: 'Mute News' }), 'nothing plays there').toBeNull()
    fireEvent.click(button('Mute Ferry times'))
    expect(sent('mute')).toEqual([{ id: '1', on: true }])
    await says('tabs', { tabs: [{ ...FERRY, muted: true }, NEWS], front: '1' })
    fireEvent.click(button('Unmute Ferry times'))
    expect(sent('mute').at(-1)).toEqual({ id: '1', on: false })
    expect(screen.queryByText(/plays without sound/)).toBeNull()
  })
  it('that is not there is said once, with what can be done', async () => {
    localStorage.removeItem('demido.browser.no-sound')
    await shown()
    await says('sound', { sound: 'shared' })
    expect(screen.queryByText(/plays without sound/), 'nothing plays yet').toBeNull()
    await says('tabs', { tabs: [PLAYS, NEWS], front: '1' })
    expect(screen.getByText(/plays without sound: sessions use Mine too/)).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Mute/ }), 'there is nothing to mute').toBeNull()
    core.reply('PATCH', /^\/browser\/profiles\/mine$/, () => ({}))
    fireEvent.click(button('Hear it…'))
    const asked = screen.getByRole('dialog', { name: 'Make Mine yours alone?' })
    expect(asked.textContent, 'it says where the sessions go').toMatch(/they use Private, without your sign-ins, instead/)
    expect(core.all('PATCH', /profiles/), 'not before the person said so').toHaveLength(0)
    fireEvent.click(within(asked).getByRole('button', { name: 'Make it mine alone' })); await settle(5)
    expect(core.last('PATCH', /profiles/).body).toEqual({ alone: true })
    expect(screen.queryByText(/plays without sound/), 'said once').toBeNull()
    expect(JSON.parse(localStorage.getItem('demido.browser.no-sound')!)).toEqual(['shared person:mine'])
  })
  it('for a window elsewhere is said to be only where Demido runs, and what was opened from elsewhere is opened again', async () => {
    localStorage.removeItem('demido.browser.no-sound')
    await shown([PLAYS])
    await says('sound', { sound: 'elsewhere' })
    expect(screen.getByText(/heard only on the computer Demido runs on/)).toBeTruthy()
    expect(screen.queryByRole('button', { name: /Hear it|Open again/ })).toBeNull()
    fireEvent.click(button('Got it'))
    expect(screen.queryByText(/plays without sound/)).toBeNull()
    await says('sound', { sound: 'again' })
    fireEvent.click(button('Open again'))
    expect(sent('withSound')).toHaveLength(1)
  })
  it('and what is the person’s alone is not offered to a session', async () => {
    core.reply('GET', /^\/browser\/profiles$/, () => ({ profiles: [{ id: 'mine', name: 'Mine', private: false, alone: true }, { id: 'work', name: 'Work', private: false, alone: false }, { id: 'private', name: 'Private', private: true, alone: false }], default: 'mine' }))
    await at('/browser?place=a'); await opens(); await says('tabs', { tabs: [tab('9', 'Tram 28', 'https://city.example/')], front: '9' })
    fireEvent.click(button('Sign-ins: Work'))
    const sets = await vi.waitFor(() => { const all = document.querySelectorAll('[role^="menuitem"]'); expect(all.length).toBeGreaterThan(1); return [...all].map((m) => m.textContent) })
    expect(sets.some((l) => /Private/.test(l!)) && !sets.some((l) => /Mine/.test(l!)), sets.join()).toBe(true)
    expect(newSessionsUse(useBrowser.getState().profiles, 'mine').map((o) => o.label)).toEqual(['Mine is yours alone: Private is used', 'Work', 'Private: nothing of yours'])
  })
})

describe('the list of all tabs', () => {
  it('follows a page that never rests, a few times a second', async () => {
    await shown()
    const news = () => act(async () => { Page.news.onmessage?.({ data: JSON.stringify({ seq: 0, id: '', at: 0, kind: 'browser.tabs', subject: 'person:mine', data: {} }) }) })
    const before = core.all('GET', /^\/browser\/tabs$/).length
    // A page that changes its title ten times a second, for a second.
    for (let n = 0; n < 10; n++) { await news(); await act(() => new Promise((r) => setTimeout(r, 100))) }
    const read = core.all('GET', /^\/browser\/tabs$/).length - before
    expect(read, 'it is not waited for').toBeGreaterThanOrEqual(2)
    expect(read, 'nor read for every change').toBeLessThanOrEqual(4)
  })
})

describe('the page as a whole', () => {
  const SITE = { site: 'boats.example', private: true, cookies: 2, stored: 5000, visited: 3 }
  const EMPTIED = { ...SITE, cookies: 0, stored: 0 }
  it('says what its site is and keeps, and lets it be cleared', async () => {
    core.reply('GET', /\/site$/, () => SITE)
    core.reply('DELETE', /\/site$/, () => EMPTIED)
    await shown()
    fireEvent.click(button(/^About this site/)); await settle(5)
    const about = screen.getByRole('dialog', { name: 'boats.example' })
    expect(about.textContent).toMatch(/connection is private/)
    expect(about.textContent).toMatch(/2 cookies in Mine/)
    expect(about.textContent, 'no site is given these').toMatch(/your place, your camera, your microphone, or notices/)
    fireEvent.click(within(about).getByRole('button', { name: 'Clear what it keeps' })); await settle(5)
    expect(core.all('DELETE', /places\/person(:|%3A)mine\/site$/)).toHaveLength(1)
    expect(about.textContent).toMatch(/no cookies in Mine/)
    expect(within(about).queryByRole('button', { name: 'Clear what it keeps' }), 'there is nothing left to clear').toBeNull()
  })
  it('is saved under the name the core gives it, or says why not', async () => {
    await shown()
    const saved: string[] = [], click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) { saved.push(this.download) })
    const urls = { create: URL.createObjectURL, revoke: URL.revokeObjectURL }
    Object.assign(URL, { createObjectURL: () => 'blob:x', revokeObjectURL: () => {} })
    try {
      core.reply('GET', /\/pdf/, () => '%PDF-')
      await act(() => savePage('person:mine', 'pdf'))
      expect(saved).toEqual(['Page.pdf'])
      core.reply('GET', /\/pdf/, () => new Refusal(422, 'invalid', 'the page has a box open'))
      await act(() => savePage('person:mine', 'pdf'))
      expect(saved).toHaveLength(1)
      expect(said()).toMatch(/Not saved\. The page has a box open\./)
    } finally { click.mockRestore(); Object.assign(URL, { createObjectURL: urls.create, revokeObjectURL: urls.revoke }) }
  })
  it('is saved to be printed from there where the window cannot print, and says so once', async () => {
    await shown()
    const saved: string[] = [], click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) { saved.push(this.download) })
    const urls = { create: URL.createObjectURL, revoke: URL.revokeObjectURL }
    Object.assign(URL, { createObjectURL: () => 'blob:x', revokeObjectURL: () => {} })
    Object.defineProperty(navigator, 'pdfViewerEnabled', { value: false, configurable: true })
    try {
      core.reply('GET', /\/pdf/, () => '%PDF-')
      await act(async () => printPage('person:mine', document)); await settle(10)
      expect(saved).toEqual(['Page.pdf'])
      expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['This window cannot print by itself. Saved to print from there: Page.pdf'])
    } finally { delete (navigator as { pdfViewerEnabled?: boolean }).pdfViewerEnabled; click.mockRestore(); Object.assign(URL, { createObjectURL: urls.create, revokeObjectURL: urls.revoke }) }
  })
  it('has a log, whose console is heard only when the person asks', async () => {
    const LOG = { requests: [{ method: 'GET', address: 'https://boats.example/a.js', kind: 'Script', status: 200, mime: '', size: 2000, failed: null }, { method: 'GET', address: 'https://boats.example/gone.png', kind: 'Image', status: 404, mime: '', size: 0, failed: null }], lines: [], console: false }
    core.reply('GET', /\/log$/, () => LOG)
    core.reply('POST', /\/log$/, () => ({ ...LOG, console: true, lines: ['console.log: hello'] }))
    render(<LogDialog live={{ owner: 'person:mine' } as never} onClose={() => {}} />); await settle(5)
    const list = screen.getByRole('region', { name: 'Requests' })
    expect(list.querySelectorAll('p')).toHaveLength(2)
    fireEvent.click(screen.getByRole('checkbox', { name: 'Only what failed' }))
    expect(list.textContent).toMatch(/404/)
    expect(list.querySelectorAll('p')).toHaveLength(1)
    expect(core.all('POST', /\/log$/), 'some pages can tell').toHaveLength(0)
    fireEvent.click(button('Hear its console')); await settle(5)
    expect(screen.getByText('console.log: hello')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Hear its console' })).toBeNull()
  })
})

it('asks for its program first, and shows the pages once it is here', async () => {
  let kept: object | null = null
  core.reply('GET', /^\/browser$/, () => ({ offered: true, kept, downloading: null, running: false, pages: [], through: 0, refused: 0 }))
  core.reply('GET', /^\/browser\/latest$/, () => ({ version: '150', url: '', size: 130_000_000 }))
  core.reply('POST', /^\/browser$/, () => { kept = { version: '150', path: '/x', size: 1, checked: 'its size' }; return kept })
  await at()
  expect(Page.live).toHaveLength(0)
  fireEvent.click(await screen.findByRole('button', { name: /^Download \(/ })); await settle(10)
  expect(said()).toMatch(/version 150/)
})
