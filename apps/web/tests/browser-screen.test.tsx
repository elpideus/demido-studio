/* The Browser screen: its keys and words, what it keeps, its tabs, its tools, a page that loads or does not, who has the
   browser, and what was done in it. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { useBrowser, type TabFacts } from '@/data/browser'
import { useReal } from '@/data/real-sessions'
import { useToasts } from '@/data/toasts'
import { Browser } from '@/features/browser'
import { forgetVisits, mostUsed, offers, useClosed, useKept, wasClosed, lastClosed, wasOn, type Visit } from '@/features/browser/kept'
import { actOf } from '@/features/browser/keys'
import { isAddress, readable, whyNot } from '@/features/browser/words'
import { LiveBrowser } from '@/features/sessions/live-browser'
import { TooltipProvider } from '@/ui'
import { FakeCore, settle } from './fake-core'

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

const tab = (id: string, title: string, address: string): TabFacts => ({ id, title, address })
const FERRY = tab('1', 'Ferry times', 'https://boats.example/times'), NEWS = tab('2', 'News', 'https://news.example/'), EMPTY = tab('3', '', 'about:blank')
const visit = (address: string, title: string, times = 1, at = Date.now()): Visit => ({ address, title, times, at })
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
  useKept.setState({ visits: [], bookmarks: [] })
  useClosed.setState({ list: [] })
  useToasts.setState({ toasts: [] })
  useBrowser.setState({ groups: null, profiles: null })
  useReal.setState({ list: [{ id: 'a', title: 'Lisbon trip' }] as never, open: {} })
  core.reply('GET', /^\/browser$/, () => ({ offered: true, kept: { version: '150', path: '/x', size: 1, checked: 'size' }, downloading: null, running: true, pages: [], through: 0, refused: 0 }))
  core.reply('GET', /^\/browser\/profiles$/, () => ({ profiles: [{ id: 'mine', name: 'Mine', private: false }, { id: 'work', name: 'Work', private: false }, { id: 'private', name: 'Private', private: true }], default: 'mine' }))
  core.reply('GET', /^\/browser\/tabs$/, () => [{ owner: 'person:mine', profile: 'mine', front: '1', tabs: [FERRY, NEWS] }, { owner: 'a', profile: 'work', front: '9', tabs: [tab('9', 'Tram 28', 'https://city.example/')] }])
  core.reply('GET', /^\/browser\/downloads/, () => [])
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
  it('counts a page once each time, not its part or its new title', () => {
    wasOn({ id: '1', title: '', address: 'https://a.example/x#one' })
    wasOn({ id: '1', title: 'X', address: 'https://a.example/x' }, true)
    wasOn({ id: '1', title: 'X', address: 'https://a.example/x' })
    wasOn({ id: '1', title: '', address: 'chrome-error://chromewebdata/' })
    expect(useKept.getState().visits.map(({ address, title, times }) => [address, title, times])).toEqual([['https://a.example/x', 'X', 2]])
    expect(JSON.parse(localStorage.getItem('demido.browser.visited')!)).toHaveLength(1)
  })
  it('forgets the last hour and leaves what was before', () => {
    const now = Date.now()
    useKept.setState({ visits: [visit('https://b.example/', 'B', 1, now), visit('https://a.example/', 'A', 1, now - 7_200_000)] })
    forgetVisits(now - 3_600_000)
    expect(useKept.getState().visits.map((v) => v.title)).toEqual(['A'])
  })
  it('knows the sites used most, each by its page used most, and no search among them', () => {
    const list = [visit('https://a.example/1', 'A1', 2), visit('https://a.example/2', 'A2', 5), visit('https://b.example/', 'B', 4), visit('https://once.example/', 'Once'), visit('https://duckduckgo.com/?q=x', 'x', 9)]
    expect(mostUsed(list, 8).map((v) => v.title)).toEqual(['A2', 'B'])
  })
  it('offers each page once: the tab that is open before the bookmark and the visit', () => {
    useKept.setState({ visits: [visit(FERRY.address, FERRY.title, 9), visit('https://boats.example/prices', 'Boat prices')], bookmarks: [{ address: FERRY.address, title: FERRY.title }] })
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
    expect(sent('newTab').at(-1)).toEqual({ address: NEWS.address })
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
    useKept.setState({ visits: [visit('https://news.example/sport', 'Sport')] })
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
  it('is said to load until it is there, and can be stopped', async () => {
    await shown()
    await goTo('slow.example')
    expect(screen.getByRole('progressbar', { name: 'The page is loading' })).toBeTruthy()
    // Its address is known at once; its page comes with its title.
    await says('tabs', { tabs: [tab('1', '', 'https://slow.example/'), NEWS], front: '1' })
    expect(button('Stop')).toBeTruthy()
    await says('tabs', { tabs: [tab('1', 'Slow', 'https://slow.example/'), NEWS], front: '1' })
    expect(screen.queryByRole('progressbar')).toBeNull()
    fireEvent.click(button('Reload'))
    expect(sent('reload')).toHaveLength(1)
    press('Escape')
    expect(sent('stop')).toHaveLength(1)
    expect(screen.queryByRole('progressbar')).toBeNull()
  })
  it('that did not open says why, and is tried again where it was going', async () => {
    await shown([EMPTY])
    await goTo('gone.example')
    await says('problem', { message: 'gone.example could not be opened (net::ERR_NAME_NOT_RESOLVED)' })
    const cover = screen.getByRole('alert')
    expect(cover.textContent).toMatch(/could not be reached/)
    expect(cover.textContent).not.toMatch(/ERR_/)
    expect(address().value, 'to be put right').toBe('gone.example')
    fireEvent.click(within(cover).getByRole('button', { name: 'Try again' }))
    expect(sent('go')).toEqual([{ address: 'gone.example' }, { address: 'gone.example' }])
    expect(screen.queryByRole('alert')).toBeNull()
    await says('tabs', { tabs: [tab('3', 'Here', 'https://gone.example/')], front: '3' })
    expect([screen.queryByRole('alert'), screen.queryByRole('progressbar')]).toEqual([null, null])
  })
  it('stays where it is when an address is refused', async () => {
    await shown()
    await goTo('192.168.1.1')
    await says('problem', { message: 'Demido’s browser does not go there' })
    expect(screen.queryByRole('alert')).toBeNull()
    expect(said()).toMatch(/not opened here/)
    expect(address().value).toBe('boats.example/times')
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
    useKept.setState({ visits: [visit('https://b.example/', 'Often', 6), visit('https://c.example/', 'Just now')], bookmarks: [{ address: 'https://d.example/', title: 'Kept' }] })
    await shown([EMPTY])
    expect(document.activeElement, 'to be typed in at once').toBe(screen.getByRole('combobox', { name: 'Search or go to' }))
    const part = (name: string) => screen.getByRole('heading', { name }).closest('section')!.textContent
    expect([part('Most used'), part('Bookmarks'), part('What you were on')]).toEqual([expect.stringContaining('Often'), expect.stringContaining('Kept'), expect.stringContaining('Just now')])
    fireEvent.click(screen.getByRole('button', { name: /Just now/ }))
    expect(sent('go')).toEqual([{ address: 'https://c.example/' }])
  })
  it('tells nothing of the person in Private', async () => {
    useKept.setState({ visits: [visit('https://b.example/', 'Often', 6)], bookmarks: [] })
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
    press('d', { ctrlKey: true })
    const side = screen.getByRole('navigation', { name: 'Browsers and bookmarks' })
    fireEvent.click(within(side).getByRole('button', { name: 'Ferry times' }))
    expect(sent('go')).toEqual([{ address: FERRY.address }])
    press('d', { ctrlKey: true })
    expect(useKept.getState().bookmarks).toEqual([])
  })
  it('history opens in a new tab of the person’s own, and is forgotten after a question', async () => {
    useKept.setState({ visits: [visit('https://b.example/', 'Once there')] })
    core.reply('POST', /tabs$/, () => true)
    await at('/browser?place=a')
    fireEvent.click(button('History')); await settle()
    fireEvent.click(button(/^Once there/)); await settle(5)
    expect(core.last('POST', /tabs$/)).toMatchObject({ path: '/browser/places/person%3Amine/tabs', body: { address: 'https://b.example/' } })
    fireEvent.click(button('History')); await settle()
    fireEvent.click(button('Forget…'))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'All of it…' }))
    expect(useKept.getState().visits).toHaveLength(1)
    fireEvent.click(await screen.findByRole('button', { name: 'Forget them all' }))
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
