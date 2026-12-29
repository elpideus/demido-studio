/* The talk with Demido is a window (DECISIONS I45), one key opens the place to ask in every layout (I46), what is in front
   goes along only when the person takes it (I46), and what Demido does is always in sight, with a stop (I47). */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { look } from '@/data/core'
import { useInFront, type Thing } from '@/data/about'
import { ASKED, newTalk, useNow, useTalk, type Working } from '@/data/desk'
import { setDraft } from '@/data/drafts'
import { HoldContext } from '@/data/holds'
import { useLocal } from '@/data/local-models'
import { useReal } from '@/data/real-sessions'
import { useSettings } from '@/data/settings'
import { useToasts } from '@/data/toasts'
import { App } from '@/app/App'
import { doIt } from '@/desktop/asked'
import { useAsking } from '@/desktop/asking'
import { Desktop } from '@/desktop/Desktop'
import { open, setOut, sideBySide, useDesk, useViews } from '@/desktop/store'
import { MemoryRouter } from 'react-router'
import { FakeCore, LATER, Refusal, settle } from './fake-core'

let core: FakeCore
const wins = () => useDesk.getState().wins
const talk = () => wins().find((w) => w.view?.kind === 'demido')
const key = async (k: string, more: object = {}, on: EventTarget = document.activeElement ?? document.body) => { fireEvent.keyDown(on as Element, { key: k, ctrlKey: true, ...more }); await settle(40) }
const box = () => document.activeElement as HTMLTextAreaElement
const session = (id: string, title: string) => ({ id, title, model: 'small', thinking: 'off', created_at: 1, updated_at: 1, messages: 0 })
const work = (session: string, title: string, waits = false): Working => ({ session, title, model: 'small', waits })
const working = (...list: Working[]) => useNow.setState({ now: { working: list, needs: [], needs_in_all: 0, unread: {}, recent: [] } })

async function desktop(layout: 'dock' | 'bar' | 'panel', width = 1600) {
  Object.defineProperties(HTMLElement.prototype, { clientWidth: { configurable: true, get: () => width }, clientHeight: { configurable: true, get: () => 900 } })
  useSettings.setState((s) => ({ core: { ...s.core, 'appearance.layout': { def: { id: 'appearance.layout', section: 'appearance', label: 'Layout', desc: '', details: null, kind: { type: 'text' }, default: 'theme', built: true }, value: layout, changed: true } } }) as never)
  window.location.hash = '#/files'
  render(<Desktop />)
  await settle(40)
  // The core made up here has nothing at work of its own.
  working()
}

beforeEach(async () => {
  Object.assign(Element.prototype, { scrollIntoView: () => {} })
  core = new FakeCore()
  // What no test here is about is never answered.
  core.reply('GET', /./, () => LATER)
  core.reply('GET', /^\/health$/, () => ({ status: 'ok', version: '0.0.0' }))
  core.reply('GET', /^\/settings\/server\.address$/, () => ({}))
  core.reply('GET', /^\/sessions$/, () => [session('s', 'A talk')])
  core.reply('GET', /^\/sessions\/\w+$/, (_, path) => ({ session: session(path.split('/')[2]!, 'A talk'), messages: [], instructions: '', answering: false, thinking_choices: null, summaries: [], context: { used: 1, limit: 1000, compact_at: 900, auto: true }, tasks: [], queued: [], changes: [] }))
  core.reply('GET', /^\/desktop\//, () => ({ layout: null }))
  localStorage.clear()
  useDesk.setState({ wins: [], kinds: {}, area: { w: 1600, h: 900 }, ready: false })
  useViews.setState({}, true)
  useSettings.setState({ core: { 'appearance.theme': { def: { id: 'appearance.theme', section: 'appearance', label: '', desc: '', details: null, kind: { type: 'text' }, default: 'system', built: true }, value: 'system', changed: false } } } as never)
  useLocal.setState({ list: { models: [{ id: 'small', state: 'loaded' }], engine: {} } } as never)
  useReal.setState({ list: [session('s', 'A talk')] as never, open: {} })
  useToasts.setState({ toasts: [] })
  useAsking.setState({ apart: false, inside: null, voice: false })
  setDraft(ASKED, '', '')
  newTalk()
  useTalk.setState({ open: false, sending: false })
  await look()
})

describe('the place to ask, from anywhere', () => {
  it('is a window of its own in the dock layout: the key opens it, again closes it, and it is moved as every other', async () => {
    await desktop('dock')
    await key('j')
    expect(box().getAttribute('aria-label')).toBe('Ask Demido')
    const one = screen.getByRole('region', { name: 'Demido' })
    for (const name of ['Pin', 'Minimize', 'Maximize', 'Out of Demido', 'Close']) expect(within(one).getByRole('button', { name })).toBeTruthy()
    // Beside its mark in the dock, not in the middle.
    expect([talk()!.x, talk()!.y]).toEqual([8, 8])
    await key('j')
    expect(talk()).toBeUndefined()
    expect(useTalk.getState().open).toBe(false)
  })

  it('comes to the front when it is behind, before it is put away', async () => {
    await desktop('dock')
    await key('j')
    act(() => void open('/files'))
    await key('j', {}, document.body)
    expect(Math.max(...wins().map((w) => w.z))).toBe(talk()!.z)
    expect(box().getAttribute('aria-label')).toBe('Ask Demido')
  })

  it('is the box in the bar in the bar layout, and a window opens only with something to read', async () => {
    await desktop('bar')
    await key('j')
    expect(box().closest('.dock')).toBeTruthy()
    expect(talk()).toBeUndefined()
    await act(async () => useTalk.setState({ session: 's' }))
    expect(talk()).toBeTruthy()
    // The keyboard stays where the person writes.
    await settle(20)
    expect(box().closest('.dock')).toBeTruthy()
    await key('j')
    expect(talk()).toBeUndefined()
  })

  it('is in the panel in the panel layout, and the talk can be taken out of it and put back', async () => {
    await desktop('panel')
    await key('j')
    expect(box().closest('.me-panel')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'The talk in a window of its own' }))
    expect(talk()).toBeTruthy()
    fireEvent.click(within(screen.getByRole('region', { name: 'Demido' })).getByRole('button', { name: 'Close' }))
    expect(talk()).toBeUndefined()
    expect(screen.getByRole('button', { name: 'The talk in a window of its own' })).toBeTruthy()
  })

  it('is over the window that is out of Demido, where the person is', async () => {
    const pop = document.implementation.createHTMLDocument()
    const out = Object.assign(new EventTarget(), { document: pop, closed: false, screenX: 0, screenY: 0, innerWidth: 900, innerHeight: 700, focus: vi.fn(), close: vi.fn() })
    vi.spyOn(window, 'open').mockReturnValue(out as never)
    await desktop('dock')
    const files = wins()[0]!.id
    await act(async () => setOut(files, { left: 0, top: 0, width: 900, height: 700 }))
    await settle(20)
    const press = async () => { act(() => void out.dispatchEvent(Object.assign(new Event('keydown', { cancelable: true }), { key: 'j', ctrlKey: true }))); await settle(40) }
    await press()
    expect(pop.querySelector('.me-askover [data-askbox]')).toBeTruthy()
    expect(talk()).toBeUndefined()
    await press()
    expect(pop.querySelector('.me-askover')).toBeNull()
  })

  it('is over the screen in the classic view, and leads to its screens', async () => {
    render(<MemoryRouter initialEntries={['/files']}><App /></MemoryRouter>)
    await settle(40)
    await key('j')
    expect(screen.getByRole('dialog', { name: 'Demido' }).contains(box())).toBe(true)
    await key('j')
    expect(screen.queryByRole('dialog', { name: 'Demido' })).toBeNull()
    // The desktop app's key for the whole computer (F49) opens it, and never closes it.
    for (let i = 0; i < 2; i++) {
      act(() => void window.dispatchEvent(new CustomEvent('demido:ask')))
      await settle(40)
      expect(screen.getByRole('dialog', { name: 'Demido' }).contains(box())).toBe(true)
    }
  })

  it('listens at once with Shift, so it can be asked by voice', async () => {
    Object.assign(navigator, { mediaDevices: { getUserMedia: () => new Promise(() => {}) } })
    await desktop('dock')
    await key('J', { shiftKey: true })
    expect(screen.getByRole('button', { name: 'Stop dictating' })).toBeTruthy()
    expect(useAsking.getState().voice).toBe(false)
  })
})

describe('who answers', () => {
  const pick = async (name: string | RegExp) => {
    fireEvent.click(screen.getByRole('button', { name: /^Who answers/ })); await settle(40)
    fireEvent.click(screen.getByRole('menuitemcheckbox', { name })); await settle(40)
  }
  beforeEach(() => {
    useLocal.setState({ list: { models: [{ id: 'small', state: 'loaded' }, { id: 'large', state: 'unloaded' }], engine: {} } } as never)
    core.reply('POST', /^\/sessions$/, (body) => ({ ...session('n', 'New'), ...(body as object) }))
    core.reply('POST', /^\/sessions\/n\/messages$/, () => LATER)
  })
  const begun = () => core.asked.filter((a) => a.method === 'POST' && a.path === '/sessions').map((a) => a.body)

  it('is said beside the box, and the core is left to choose until the person does', async () => {
    await desktop('dock'); await key('j')
    expect(screen.getByRole('button', { name: 'Who answers: small' })).toBeTruthy()
    fireEvent.change(box(), { target: { value: 'Hello' } }); fireEvent.keyDown(box(), { key: 'Enter' }); await settle(40)
    expect(begun()).toEqual([{}])
  })

  it('is the one the person picks for the next talk', async () => {
    await desktop('dock'); await key('j')
    await pick('large')
    expect(screen.getByRole('button', { name: 'Who answers: large' })).toBeTruthy()
    // The keyboard is back in the box, to write at once.
    expect(box().getAttribute('aria-label')).toBe('Ask Demido')
    const at = within(screen.getByRole('region', { name: 'Demido' })).getByRole('textbox', { name: 'Ask Demido' })
    fireEvent.change(at, { target: { value: 'Hello' } }); fireEvent.keyDown(at, { key: 'Enter' }); await settle(40)
    expect(begun()).toEqual([{ model: 'large' }])
  })

  it('changes in the talk that is open, and only there', async () => {
    core.reply('PATCH', /^\/sessions\/s$/, (body) => ({ ...session('s', 'A talk'), ...(body as object) }))
    useTalk.setState({ session: 's' })
    await desktop('dock'); await key('j')
    await pick('large')
    expect(core.asked.find((a) => a.method === 'PATCH')).toMatchObject({ path: '/sessions/s', body: { model: 'large' } })
    expect(useTalk.getState().model).toBeNull()
  })

  it('says who reads the thing that goes along, which is not always who answers else', async () => {
    localStorage.setItem('demido.askModel', 'large')
    await desktop('dock'); await key('j')
    act(() => useTalk.setState({ along: { about: { kind: 'mail', account: 'a', folder: 'INBOX', uid: 7 }, title: 'The lease' } as never }))
    expect(screen.getByRole('button', { name: 'Who answers: large' })).toBeTruthy()
    act(() => useTalk.setState({ along: null }))
    expect(screen.getByRole('button', { name: 'Who answers: small' })).toBeTruthy()
  })

  it('is what everything new begins with, once the person says so', async () => {
    core.reply('PUT', /^\/settings\/sessions\.model$/, (body) => ({ value: (body as { value: string }).value }))
    await desktop('dock')
    const def = { id: 'sessions.model', section: 'sessions', label: 'Begin new sessions with', desc: '', details: null, kind: { type: 'text' }, default: '', built: true }
    useSettings.setState((s) => ({ core: { ...s.core, 'sessions.model': { def, value: '', changed: false } } }) as never)
    await key('j')
    await pick('large'); await pick('Begin everything new with it'); await settle(260)
    expect(core.last('PUT', /^\/settings\/sessions\.model$/).body).toEqual({ value: 'large' })
    // From here on also in a talk that is new.
    newTalk(); await settle(40)
    expect(screen.getByRole('button', { name: 'Who answers: large' })).toBeTruthy()
  })
})

describe('what is in front', () => {
  const mail: Thing = { about: { kind: 'mail', account: 'a', folder: 'INBOX', uid: 7 }, title: 'The lease' }
  function Mail() { useInFront(mail); return null }
  async function withMail() {
    await desktop('dock')
    render(<HoldContext.Provider value={wins()[0]!.id}><Mail /></HoldContext.Provider>)
    await key('j')
  }
  const write = (text: string) => { fireEvent.change(box(), { target: { value: text } }); fireEvent.keyDown(box(), { key: 'Enter' }) }

  it('is offered by name, and does not go along unless it is taken', async () => {
    core.reply('POST', /^\/sessions\/s\/messages$/, () => ({ said: { id: 'm1', session_id: 's', seq: 1, role: 'user', content: 'x', state: 'done', steps: [], created_at: 1 }, answer: { id: 'm2', session_id: 's', seq: 2, role: 'assistant', content: '', state: 'answering', steps: [], created_at: 1 } }))
    core.reply('POST', /^\/sessions$/, () => session('s', 'A talk'))
    await withMail()
    expect(screen.getByRole('button', { name: 'With the mail: The lease' })).toBeTruthy()
    write('What is the weather?')
    await settle(30)
    expect(core.all('POST', /^\/ask$/)).toEqual([])
    expect(JSON.stringify(core.all('POST', /messages$/).map((a) => a.body))).not.toContain('lease')
  })

  it('goes along once taken, shown until then, and can be taken away again', async () => {
    core.reply('POST', /^\/ask$/, () => session('s', 'About: The lease'))
    await withMail()
    fireEvent.click(screen.getByRole('button', { name: 'With the mail: The lease' }))
    fireEvent.click(screen.getByRole('button', { name: 'Leave the mail out' }))
    expect(useTalk.getState().along).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'With the mail: The lease' }))
    expect(screen.getByRole('group', { name: 'Goes along: the mail The lease' })).toBeTruthy()
    write('By when?')
    await settle(30)
    expect(core.last('POST', /^\/ask$/).body).toEqual({ about: mail.about, question: 'By when?', model: 'small' })
    expect(useTalk.getState()).toMatchObject({ session: 's', along: null })
  })

  it('stays taken, and the words come back, when it could not be asked', async () => {
    core.reply('POST', /^\/ask$/, () => new Refusal(400, 'invalid', 'That mail is gone.'))
    await withMail()
    fireEvent.click(screen.getByRole('button', { name: 'With the mail: The lease' }))
    write('By when?')
    await settle(30)
    expect(box().value).toBe('By when?')
    expect(useTalk.getState().along).toEqual(mail)
    expect(useToasts.getState().toasts.at(-1)!.text).toContain('That mail is gone.')
  })
})

describe('the talk and what a model does with the windows', () => {
  it('stays, over what was moved, and is not one of those side by side', async () => {
    await desktop('dock')
    await key('j')
    doIt('t1', { kind: 'arrange', windows: [{ name: 'Email', place: 'left' }, { name: 'Files', place: 'right' }] })
    expect(talk()!.z).toBe(Math.max(...wins().map((w) => w.z)))
    const said = doIt('t2', { kind: 'arrange', windows: [{ name: 'Demido', place: 'close' }] })
    expect(said.came).toMatchObject([{ outcome: 'stays', why: 'talk' }])
    act(() => sideBySide())
    expect(talk()!.snap).toBeNull()
    expect(wins().filter((w) => w.snap).map((w) => w.app).sort()).toEqual(['email', 'files'])
  })
})

describe('what Demido is doing', () => {
  /** The windows away from the corner where the card is. */
  const aside = () => useDesk.setState((s) => ({ wins: s.wins.map((w) => ({ ...w, x: 700, y: 0, w: 800, h: 900 })) }))

  it('is in sight with its model, its step and a stop that works, several at once', async () => {
    await desktop('dock')
    act(() => { aside(); working(work('a', 'Sort the invoices'), work('b', 'Read the news', true)); useNow.setState({ doing: { a: { tool: 'read_file', args: { path: 'july.pdf' }, state: 'running', result: '' } as never } }) })
    expect(screen.queryByRole('region', { name: 'What Demido is doing' })).toBeNull()
    await settle(900)
    const now = screen.getByRole('region', { name: 'What Demido is doing' })
    expect(now.textContent).toContain('small · ')
    expect(now.textContent).toContain('july.pdf')
    expect(now.textContent).toContain('Waits for your answer')
    fireEvent.click(within(now).getByRole('button', { name: 'Stop Sort the invoices' }))
    await settle(10)
    expect(core.all('POST', /^\/sessions\/a\/stop$/)).toHaveLength(1)
    // Made small, it still says how much is going on.
    fireEvent.click(within(now).getByRole('button', { name: /2 things at work, waiting for you/ }))
    expect(within(now).queryByRole('button', { name: /^Stop/ })).toBeNull()
    expect(now.textContent).toContain('2 things at work')
    act(() => working())
    expect(screen.queryByRole('region', { name: 'What Demido is doing' })).toBeNull()
  })

  it('lies over no window: there the mark says how many, and Demido\'s window lists them', async () => {
    await desktop('dock')
    act(() => { aside(); working(work('a', 'Sort the invoices'), work('b', 'Read the news', true)) })
    await settle(900)
    const card = () => screen.queryByRole('region', { name: 'What Demido is doing' })
    const mark = () => screen.getByRole('button', { name: /^Ask Demido\. / })
    expect(card()).toBeTruthy()
    act(() => { open('/files'); useDesk.setState((s) => ({ wins: s.wins.map((w) => ({ ...w, minimized: false, x: 0, y: 0, w: 1600, h: 900 })) })) })
    expect(card()).toBeNull()
    expect(mark().getAttribute('aria-label')).toBe('Ask Demido. 2 things at work')
    expect(mark().textContent).toContain('2')
    // Moved out of that corner, it is back.
    act(aside)
    expect(card()).toBeTruthy()
    fireEvent.click(mark())
    await settle(40)
    expect(card()).toBeNull()
    expect(within(screen.getByRole('region', { name: 'Demido' })).getByRole('button', { name: 'Stop Sort the invoices' })).toBeTruthy()
  })

  it('is in the bar and in the panel of those layouts, and not said twice', async () => {
    await desktop('panel')
    act(() => working(work('a', 'Sort the invoices')))
    await settle(900)
    expect(screen.getAllByRole('button', { name: 'Stop Sort the invoices' })).toHaveLength(1)
    expect(screen.getByRole('button', { name: 'Stop Sort the invoices' }).closest('.me-panel')).toBeTruthy()
  })

  it('leaves out the session in front, which says it itself', async () => {
    await desktop('dock')
    act(() => { open('/sessions/s'); working(work('s', 'A talk')) })
    await settle(900)
    expect(screen.queryByRole('region', { name: 'What Demido is doing' })).toBeNull()
  })
})
