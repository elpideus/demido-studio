/* What falls between the parts of the desktop: a notice and a picture that covers its place, a window out of Demido that
   is asked for, the talk in one window and its key in another, Undo on a desktop whose size changed (DECISIONS I44 to
   I49). */
import { useState } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { ScrollText } from 'lucide-react'
import { look } from '@/data/core'
import type { Thing } from '@/data/about'
import { ASKED, newTalk, useNow, useTalk } from '@/data/desk'
import { setDraft } from '@/data/drafts'
import { useLocal } from '@/data/local-models'
import { startNotices, useNotices } from '@/data/notices'
import { useReal } from '@/data/real-sessions'
import { setDesktopNotices } from '@/data/schedules'
import { useSettings } from '@/data/settings'
import { useToasts } from '@/data/toasts'
import { doIt } from '@/desktop/asked'
import { useAsking } from '@/desktop/asking'
import { Desktop } from '@/desktop/Desktop'
import { load, minimize, open, setArea, setOut, snap, togglePin, useDesk, useRaised, useViews } from '@/desktop/store'
import { showSeen, type Seen } from '@/desktop/viewers'
import { show } from '@/desktop/views'
import { posters, StoryViewer, type Story } from '@/features/messages/stories'
import { useProviders } from '@/data/providers'
import { FakeCore, LATER, settle } from './fake-core'

let core: FakeCore
const wins = () => useDesk.getState().wins
const talk = () => wins().find((w) => w.view?.kind === 'demido')
const front = () => wins().filter((w) => !w.minimized && !w.out).sort((a, b) => b.z - a.z)[0]
const session = (id: string, title: string) => ({ id, title, model: 'small', thinking: 'off', created_at: 1, updated_at: 1, messages: 0 })
const all: Seen[] = ['a', 'b', 'c'].map((src, n) => ({ src, kind: 'image', who: 'Xenia', when: `at 0${n}:00` }))
const key = async (k: string, more: object = {}, on: EventTarget = document.activeElement ?? document.body) => { fireEvent.keyDown(on as Element, { key: k, ctrlKey: true, ...more }); await settle(40) }
const setting = (id: string, value: unknown) => ({ [id]: { def: { id, section: 'x', label: id, desc: '', details: null, kind: { type: 'text' }, default: '', built: true }, value, changed: true } })

async function desktop(layout: 'dock' | 'bar' | 'panel', size = { w: 1600, h: 900 }) {
  Object.defineProperties(HTMLElement.prototype, { clientWidth: { configurable: true, get: () => size.w }, clientHeight: { configurable: true, get: () => size.h } })
  useSettings.setState((s) => ({ core: { ...s.core, ...setting('appearance.layout', layout) } }) as never)
  window.location.hash = '#/files'
  render(<Desktop />)
  await settle(40)
  act(() => useNow.setState({ now: { working: [], needs: [], needs_in_all: 0, unread: {}, recent: [] } }))
}
/** A window of the system, as a browser gives one. */
function popUp() {
  const page = document.implementation.createHTMLDocument()
  const pop = Object.assign(new EventTarget(), { document: page, closed: false, screenX: 0, screenY: 0, innerWidth: 900, innerHeight: 700, focus: vi.fn(), close: vi.fn() })
  vi.spyOn(window, 'open').mockReturnValue(pop as never)
  const press = async (k: string) => { act(() => void pop.dispatchEvent(Object.assign(new Event('keydown', { cancelable: true }), { key: k, ctrlKey: true }))); await settle(40) }
  return { pop, page, press }
}
const comes = async (path: string) => { await act(async () => core.news.tells('notice.new', null, { seq: 1, at: Date.now(), kind: 'question', title: 'Trip', text: 'Delete the file?', path, waits: true, quiet: false })); await settle(20) }
const press = async () => { act(() => useToasts.getState().toasts.at(-1)!.action!.run()); await settle(30) }

beforeEach(async () => {
  vi.restoreAllMocks()
  Object.assign(Element.prototype, { scrollIntoView: () => {} })
  core = new FakeCore()
  core.reply('GET', /./, () => LATER)
  core.reply('GET', /^\/health$/, () => ({ status: 'ok', version: '0.0.0' }))
  core.reply('GET', /^\/settings\/server\.address$/, () => ({}))
  core.reply('GET', /^\/sessions$/, () => [session('s', 'A talk')])
  core.reply('GET', /^\/sessions\/\w+$/, (_, path) => ({ session: session(path.split('/')[2]!, 'A talk'), messages: [], instructions: '', answering: false, thinking_choices: null, summaries: [], context: { used: 1, limit: 1000, compact_at: 900, auto: true }, tasks: [], queued: [], changes: [] }))
  core.reply('GET', /^\/desktop\//, () => ({ layout: null }))
  core.reply('GET', /^\/notices$/, () => ({ notices: [], seen: 0, quiet_until: 0 }))
  localStorage.clear()
  useDesk.setState({ wins: [], kinds: {}, area: { w: 1600, h: 900 }, ready: false })
  useViews.setState({}, true)
  useRaised.setState({ wins: [] })
  useSettings.setState({ core: setting('appearance.theme', 'system') } as never)
  useLocal.setState({ list: { models: [{ id: 'small', state: 'loaded' }], engine: {} } } as never)
  useReal.setState({ list: [session('s', 'A talk')] as never, open: {} })
  useToasts.setState({ toasts: [] })
  useNotices.setState({ now: null, problem: null })
  useAsking.setState({ apart: false, inside: null, voice: false })
  setDraft(ASKED, '', '')
  newTalk()
  useTalk.setState({ open: false, sending: false })
  await look()
  startNotices()
})

describe('a notice', () => {
  it('leads to its session when a picture lies over it', async () => {
    await desktop('dock')
    const s = open('/sessions/s')!
    await settle(20)
    act(() => showSeen(all[0]!, all, s))
    await settle(20)
    vi.spyOn(document, 'hasFocus').mockReturnValue(true)
    await comes('/sessions/s')
    expect(useToasts.getState().toasts.at(-1)?.text).toContain('Delete the file?')
    await press()
    expect(front()?.id).toBe(s)
  })

  it('is wanted or not on the computer’s desktop in one place, though Schedules and the bell both ask', async () => {
    vi.stubGlobal('Notification', Object.assign(vi.fn(), { permission: 'granted', requestPermission: async () => 'granted' }))
    vi.stubGlobal('isSecureContext', true)
    core.reply('GET', /^\/schedules/, () => [])
    core.reply('GET', /^\/notices$/, () => ({ notices: [], seen: 0, quiet_until: 0 }))
    await desktop('dock')
    act(() => void open('/schedules'))
    await settle(40)
    const there = screen.getByRole('button', { name: 'Notices on the desktop' })
    expect(there.getAttribute('aria-pressed')).toBe('false')
    await act(async () => void await setDesktopNotices(true))
    expect(there.getAttribute('aria-pressed')).toBe('true')
    vi.unstubAllGlobals()
  })

  it('brings a window that is out of Demido to the front of the screen', async () => {
    const { pop } = popUp()
    await desktop('dock')
    const s = open('/sessions/s')!
    await act(async () => setOut(s, { left: 0, top: 0, width: 900, height: 700 }))
    await settle(20)
    pop.focus.mockClear()
    await comes('/sessions/s')
    await press()
    expect(pop.focus).toHaveBeenCalled()
  })
})

describe('a picture', () => {
  it('opened from a window out of Demido brings the desktop it opens on to the front', async () => {
    popUp()
    const main = vi.spyOn(window, 'focus').mockImplementation(() => {})
    await desktop('dock')
    const files = wins()[0]!.id
    await act(async () => setOut(files, { left: 0, top: 0, width: 900, height: 700 }))
    await settle(20)
    main.mockClear()
    act(() => showSeen(all[0]!, all, files))
    expect(main).toHaveBeenCalled()
  })
})

describe('what was taken along', () => {
  const mail: Thing = { about: { kind: 'mail', account: 'a', folder: 'INBOX', uid: 7 }, title: 'The lease' }

  it('is seen, and can be left out, in the box of the home screen too', async () => {
    core.reply('POST', /^\/ask$/, () => session('s', 'About: The lease'))
    await desktop('dock')
    act(() => { useTalk.setState({ open: false, along: mail }); for (const w of wins()) minimize(w.id) })
    await settle(20)
    const home = screen.getByRole('region', { name: 'Home' })
    expect(within(home).getByRole('group', { name: 'Goes along: the mail The lease' })).toBeTruthy()
    fireEvent.click(within(home).getByRole('button', { name: 'Leave the mail out' }))
    expect(useTalk.getState().along).toBeNull()
    expect(within(home).queryByRole('group')).toBeNull()
  })
})

describe('the key to ask', () => {
  it('opens the talk on the desktop while it is open in a window out of Demido', async () => {
    const { page, press } = popUp()
    await desktop('dock')
    const files = wins()[0]!.id
    await act(async () => setOut(files, { left: 0, top: 0, width: 900, height: 700 }))
    await settle(20)
    await press('j')
    expect(page.querySelector('.me-askover')).toBeTruthy()
    await key('j')
    expect(talk()).toBeTruthy()
    expect((document.activeElement as HTMLElement).matches('[data-askbox]')).toBe(true)
    expect(page.querySelector('.me-askover')).toBeNull()
  })
})

describe('the key to ask, again', () => {
  it('puts the talk away in the panel too, and gives the keyboard back', async () => {
    await desktop('panel')
    act(() => useTalk.setState({ session: 's' }))
    await key('j')
    expect((document.activeElement as HTMLElement).closest('.me-panel')).toBeTruthy()
    expect(useTalk.getState().open).toBe(true)
    await key('j')
    expect(document.activeElement).toBe(document.body)
    expect(useTalk.getState().open).toBe(false)
    // As narrow as the page is in a test, the panel lies over the windows, and goes.
    expect(screen.queryByRole('complementary', { name: 'Demido' })).toBeNull()
  })
})

describe('the box to ask in', () => {
  it('keeps the words while there is no model to answer, and the talk says what to do first, once', async () => {
    useLocal.setState({ list: { models: [], engine: {} } } as never)
    useProviders.setState({ providers: [] } as never)
    await desktop('dock')
    await key('j')
    act(() => setDraft(ASKED, '', 'What is on today?'))
    fireEvent.keyDown(document.activeElement!, { key: 'Enter' }); await settle(30)
    expect(core.all('POST', /./)).toHaveLength(0)
    expect((document.activeElement as HTMLTextAreaElement).value).toBe('What is on today?')
    expect(screen.getAllByText('Choose a model first')).toHaveLength(1)
    expect(useToasts.getState().toasts).toHaveLength(0)
  })

  it('keeps its last lines in sight while more is typed than it has room for', async () => {
    await desktop('dock')
    await key('j')
    const box = document.activeElement as HTMLTextAreaElement
    expect(box.tagName).toBe('TEXTAREA')
    // As a browser does: a box that is as high as its words is not scrolled any more.
    Object.defineProperty(box.style, 'height', { configurable: true, set: (h: string) => { if (h === 'auto') box.scrollTop = 0 } })
    box.scrollTop = 120
    fireEvent.change(box, { target: { value: 'one\ntwo\nthree\nfour\nfive\nsix\nseven' } })
    expect(box.scrollTop).toBe(120)
  })
})

describe('the keys of a window that shows something', () => {
  it('turn the picture with an arrow, and leave the arrows of the desktop to it', async () => {
    await desktop('dock')
    act(() => showSeen(all[1]!, all, wins()[0]!.id))
    await settle(20)
    const one = front()!
    await key('ArrowLeft', { altKey: true })
    expect(wins().find((w) => w.id === one.id)!.snap).toBe('left')
    expect(screen.getByRole('region', { name: 'Xenia · at 01:00' })).toBeTruthy()
  })
})

describe('stories in their window', () => {
  const story = (who: string, id: string, at: number, more: Partial<Story> = {}) => ({ who, who_name: who, id, at, expires: Date.now() + 1e6, text: `${who} ${id}`, media: null, extra: null, seen: false, mine: false, file: false, ...more }) as unknown as Story
  /** Draws them as the core has them: read again each time one was seen or taken away. */
  function tell(kept: Story[], start: string) {
    core.reply('POST', /\/seen$/, (_, path) => { const [, who, id] = /stories\/(\w+)\/(\w+)\/seen/.exec(path)!; kept = kept.map((s) => (s.who === who && s.id === id ? { ...s, seen: true } : s)); return {} })
    core.reply('DELETE', /\/stories\//, (_, path) => { kept = kept.filter((s) => s.id !== path.split('/').at(-1)); return {} })
    const Kept = () => {
      const [now, setNow] = useState(kept)
      return <StoryViewer account="acc" service="WhatsApp" people={posters(now)} start={start} onClose={() => {}} onChanged={() => setNow(kept)} />
    }
    render(<Kept />)
    return settle(30)
  }
  const at = Date.now()

  it('go on from one person to the next, though looking at them puts them in another order', async () => {
    await tell([story('Ann', 'a', at - 1000), story('Ben', 'b', at - 2000), story('Cleo', 'c', at - 3000)], 'Ann')
    expect(screen.getByText('Ann a')).toBeTruthy()
    expect(core.all('POST', /seen$/)).toHaveLength(1)
    fireEvent.keyDown(document.body, { key: 'ArrowRight' }); await settle(30)
    expect(screen.getByText('Ben b')).toBeTruthy()
    fireEvent.keyDown(document.body, { key: 'ArrowRight' }); await settle(30)
    expect(screen.getByText('Cleo c')).toBeTruthy()
    fireEvent.keyDown(document.body, { key: 'ArrowLeft' }); await settle(30)
    expect(screen.getByText('Ben b')).toBeTruthy()
  })

  it('show the one after the one taken away', async () => {
    const own = (id: string, n: number) => story('me', id, at - n, { mine: true })
    await tell([own('a', 3000), own('b', 2000), own('c', 1000)], 'me')
    fireEvent.click(screen.getByRole('button', { name: 'Take it away' })); await settle(30)
    expect(screen.getByText('me b')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Take it away' })); await settle(30)
    expect(screen.getByText('me c')).toBeTruthy()
  })

  it('are seen, and their time runs, only once the picture is there; one that does not come says so', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    try {
      await tell([story('Ann', 'a', at - 1000, { text: '', media: { kind: 'image' } as never }), story('Ben', 'b', at - 2000)], 'Ann')
      const picture = () => document.querySelector<HTMLImageElement>('img.sty__media')!
      expect(screen.getByText('Fetching it…')).toBeTruthy()
      await act(async () => vi.advanceTimersByTime(20_000))
      fireEvent.error(picture()); await settle(20)
      expect(screen.getByRole('alert').textContent).toContain('The picture could not be fetched.')
      await act(async () => vi.advanceTimersByTime(20_000))
      expect(core.all('POST', /seen$/)).toHaveLength(0)
      const first = picture()
      fireEvent.click(screen.getByRole('button', { name: 'Try again' })); await settle(20)
      expect(picture()).not.toBe(first)
      fireEvent.load(picture()); await settle(20)
      expect(screen.queryByText('Fetching it…')).toBeNull()
      expect(core.all('POST', /Ann\/a\/seen$/)).toHaveLength(1)
      await act(async () => vi.advanceTimersByTime(6_000)); await settle(20)
      expect(screen.getByText('Ben b')).toBeTruthy()
    } finally { vi.useRealTimers() }
  })

  it('leave the arrows with Ctrl and Alt to the desktop', async () => {
    await tell([story('Ann', 'a', at - 1000), story('Ben', 'b', at - 2000)], 'Ann')
    fireEvent.keyDown(document.body, { key: 'ArrowRight', ctrlKey: true, altKey: true }); await settle(30)
    expect(screen.getByText('Ann a')).toBeTruthy()
  })
})

describe('putting back what a model did', () => {
  it('puts the windows back though the desktop has another size by then', async () => {
    useDesk.setState({ ready: true })
    const a = open('/files')!, b = open('/email')!
    const at = (id: string) => { const { x, y, w, h, snap } = wins().find((o) => o.id === id)!; return { x, y, w, h, snap } }
    const before = [at(a), at(b)]
    act(() => void doIt('u1', { kind: 'change', layout: 'panel', all: 'side-by-side' }))
    // The panel takes its place, and the desktop is narrower; then it goes again.
    act(() => setArea(1200, 900))
    act(() => void doIt('u2', { kind: 'undo', what: 'u1' }))
    act(() => setArea(1600, 900))
    expect([at(a), at(b)]).toEqual(before)
  })

  it('says what a part of Settings did not do: closed where it is open, and not moved while it is pinned', () => {
    useDesk.setState({ ready: true })
    const id = open('/settings/voice')!
    const ask = (place: 'left' | 'close', name = 'the voice settings') => { let came!: ReturnType<typeof doIt>['came']; act(() => { came = doIt(`p${place}`, { kind: 'arrange', windows: [{ name, place }] }).came }); return came[0]! }
    act(() => togglePin(id))
    expect(ask('left', 'the appearance settings')).toMatchObject({ outcome: 'stays', why: 'pinned' })
    expect(wins()[0]!.snap).toBeNull()
    act(() => { togglePin(id); open('/settings/voice') })
    expect(ask('close').outcome).toBe('done')
    expect(wins()).toEqual([])
  })

  it('does not open an app a second time that the person opened again since', () => {
    useDesk.setState({ ready: true })
    open('/files'); open('/sessions/s')
    act(() => void doIt('u5', { kind: 'arrange', windows: [{ name: 'files', place: 'close' }, { name: 'sessions', place: 'close' }] }))
    expect(wins()).toEqual([])
    act(() => void open('/files'))
    act(() => void doIt('u6', { kind: 'undo', what: 'u5' }))
    expect(wins().map((w) => w.app).sort()).toEqual(['files', 'sessions'])
  })

  it('leaves a window the person snapped elsewhere since', () => {
    useDesk.setState({ ready: true })
    const a = open('/files')!
    open('/email')
    act(() => void doIt('u3', { kind: 'change', all: 'side-by-side' }))
    act(() => snap(a, 'max'))
    act(() => setArea(1200, 900))
    act(() => void doIt('u4', { kind: 'undo', what: 'u3' }))
    expect(wins().find((w) => w.id === a)!.snap).toBe('max')
  })
})

describe('the start', () => {
  it('keeps what was opened before the kept windows were read', async () => {
    core.reply('GET', /^\/desktop\//, () => LATER)
    useDesk.setState({ ready: false })
    const reading = load()
    await settle(10)
    const id = show({ kind: 'text', title: 'A log', icon: ScrollText, body: 'words' }, 'log', null)
    await core.last('GET', /^\/desktop\//).answer({ layout: { version: 1, wins: [{ id: 'f', app: 'files', path: '/files', x: 10, y: 10, w: 600, h: 500, minimized: false, snap: null, restore: null, pinned: false, z: 4, out: null }], area: { w: 1600, h: 900 } } })
    await reading
    expect(wins().map((w) => w.id).sort()).toEqual([id, 'f'].sort())
    expect(front()?.id).toBe(id)
  })
})

describe('the dock', () => {
  it('brings an app whose window is out of Demido to the front, and does not put it down unseen', async () => {
    const { pop } = popUp()
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 900, 900))
    await desktop('dock')
    const s = open('/sessions/s')!
    await act(async () => setOut(s, { left: 0, top: 0, width: 900, height: 700 }))
    await settle(20)
    pop.focus.mockClear()
    fireEvent.click(within(screen.getByRole('navigation', { name: 'Demido Studio' })).getByRole('button', { name: 'Sessions' }))
    expect(pop.focus).toHaveBeenCalled()
    expect(wins().find((w) => w.id === s)?.minimized).toBeFalsy()
  })

  /** Sizes as a browser gives them: `offsetWidth` is rounded, what is measured exactly is not. */
  const exact = (el: Element): number => {
    if (el.matches('.dock__items')) { const n = el.querySelectorAll('.dock__item').length; return n * 40.3125 + (n - 1) * 4 + (el.querySelectorAll('.dock__group').length - 1) * 13 }
    if (el.matches('.dock')) return exact(el.querySelector('.dock__items')!) + 116.625 + (el.querySelector('.dock__pager') ? 32 : 0)
    return 0
  }
  /** Draws the dock with these sizes. */
  const drawn = () => {
    vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockImplementation(function (this: HTMLElement) { return Math.round(exact(this)) })
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) { return new DOMRect(0, 0, exact(this), 0) })
    const css = document.head.appendChild(document.createElement('style'))
    css.textContent = '[data-launcher] { width: 40.3125px }'
    return css
  }
  it('settles whatever its width, with the last of its apps in front', async () => {
    const css = drawn()
    await desktop('panel')
    act(() => open('/messages/telegram'))
    for (let w = 580; w <= 640; w++) act(() => setArea(w, 600))
    css.remove()
    expect(screen.getByRole('button', { name: 'Search, and all apps' })).toBeTruthy()
  })

  it('shows the app in front also when there is less room for its apps than when it came to the front', async () => {
    const css = drawn()
    await desktop('panel')
    act(() => setArea(1600, 600))
    act(() => open('/settings'))
    const shown = () => document.querySelector('.dock .dock__item[data-front]')?.getAttribute('aria-label')
    expect(shown()).toBe('Settings')
    act(() => setArea(480, 600))
    expect(document.querySelector('.dock__pager')).toBeTruthy()
    expect(shown()).toBe('Settings')
    css.remove()
  })
})

describe('the edges of a window', () => {
  /** Takes hold of an edge, goes there and lets go. */
  async function pull(edge: string, by: { x: number; y: number }) {
    const handle = document.querySelector<HTMLElement>(`.win[data-front] .win__edge[data-edge="${edge}"]`)!
    handle.setPointerCapture = () => {}
    const at = (type: string, x: number, y: number) => act(() => void handle.dispatchEvent(Object.assign(new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: y }), { pointerId: 1 })))
    at('pointerdown', 500, 400); at('pointermove', 500 + by.x, 400 + by.y); at('pointerup', 500 + by.x, 400 + by.y)
    await settle(20)
    const { x, y, w, h } = front()!
    return { x, y, w, h }
  }

  it('follow the pointer as far as the desktop goes, and never to where they could not be taken hold of again', async () => {
    await desktop('dock')
    const area = document.querySelector<HTMLElement>('.desk__area')!
    area.getBoundingClientRect = () => ({ left: 64, top: 8, width: 1528, height: 884, right: 1592, bottom: 892, x: 64, y: 8 }) as DOMRect
    const id = front()!.id
    act(() => useDesk.setState((s) => ({ wins: s.wins.map((w) => (w.id === id ? { ...w, x: 100, y: 50, w: 900, h: 600, snap: null } : w)) })))
    expect(await pull('se', { x: 40, y: 30 })).toEqual({ x: 100, y: 50, w: 940, h: 630 })
    // The pointer has left Demido's window: at the right and below, then at the left and above.
    expect(await pull('se', { x: 3000, y: 2000 })).toEqual({ x: 100, y: 50, w: 1428, h: 834 })
    expect(await pull('nw', { x: -3000, y: -2000 })).toEqual({ x: 0, y: 0, w: 1528, h: 884 })
    // Too small, from the left: the other side stays where it is.
    const least = await pull('w', { x: 5000, y: 0 })
    expect([least.x + least.w, least.w < 500]).toEqual([1528, true])
    // One that lies half outside may be made smaller, and not larger.
    act(() => useDesk.setState((s) => ({ wins: s.wins.map((w) => (w.id === id ? { ...w, x: 1000, y: 50, w: 900, h: 600 } : w)) })))
    expect((await pull('e', { x: 200, y: 0 })).w).toBe(900)
    expect((await pull('e', { x: -100, y: 0 })).w).toBe(800)
  })
})
