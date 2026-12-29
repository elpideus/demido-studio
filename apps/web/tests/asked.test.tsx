/* Demido's desktop used by a model (DECISIONS I42 to I44): what the window does when the core asks, what it refuses, and
   putting it back. Each thing that must not be possible has a test of its own. */
import { useRef, useState } from 'react'
import { beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { coreGet, PAGE } from '@/data/core'
import { useDraft } from '@/data/drafts'
import { heldBy, HoldContext, typedIn } from '@/data/holds'
import { useReal } from '@/data/real-sessions'
import { setting, setSetting } from '@/data/settings'
import { useToasts } from '@/data/toasts'
import { CLASSIC, doIt, watchAsked, type Answer, type Do } from '@/desktop/asked'
import { useKeyboardInFront } from '@/desktop/keyboard'
import { meant } from '@/desktop/names'
import { focus, open, setOut, togglePin, useDesk, useRaised } from '@/desktop/store'
import { FakeCore, Refusal, settle } from './fake-core'

let core: FakeCore
let n = 0
const wins = () => useDesk.getState().wins
const one = (app: string) => wins().find((w) => w.app === app)!
/** Asked for as the core asks, answered at once. */
const ask = (what: Do) => { const id = `a${++n}`; let got!: Answer; act(() => { got = doIt(id, what) }); return { id, ...got } }
const arrange = (...windows: [name: string, place: Extract<Do, { kind: 'arrange' }>['windows'][number]['place']][]) => ask({ kind: 'arrange', windows: windows.map(([name, place]) => ({ name, place })) })
const session = (id: string, title: string) => ({ id, title }) as never

beforeEach(() => {
  core = new FakeCore()
  useDesk.setState({ wins: [], area: { w: 1600, h: 1000 }, ready: true })
  useRaised.setState({ wins: [] })
  useReal.setState({ list: [session('one', 'Trip to Rome'), session('two', 'Salary talks')] })
  useToasts.setState({ toasts: [] })
  setSetting('appearance.theme', 'dark'); setSetting('appearance.layout', 'theme')
})

describe('arranging the windows', () => {
  it('puts the mail on the left and the chart on the right in one go, and back with one press', () => {
    open('/sessions/one')
    const before = JSON.stringify(wins())
    const did = arrange(['my mail', 'left'], ['the chart', 'right'])
    expect(did.came.map((c) => [c.app, c.outcome])).toEqual([['Email', 'done'], ['Markets', 'done']])
    expect([one('email').snap, one('markets').snap]).toEqual(['left', 'right'])
    expect(did.windows.map((w) => [w.name, w.at, w.front])).toEqual([['Markets', 'right', true], ['Email', 'left', false], ['Sessions', 'free', false]])
    expect(ask({ kind: 'undo', what: did.id }).changed).toBe(true)
    expect(JSON.stringify(wins())).toBe(before)
    // From the notice first, then from the answer: it is as it was, and stays so.
    expect(ask({ kind: 'undo', what: did.id }).changed).toBe(true)
    expect(ask({ kind: 'undo', what: 'never' }).changed).toBe(false)
  })

  it('leaves what the person did since when it is put back', () => {
    open('/email'); open('/files')
    const did = arrange(['mail', 'left'], ['files', 'right'])
    act(() => useDesk.setState({ wins: wins().map((w) => (w.app === 'files' ? { ...w, snap: null, x: 40, y: 50 } : w)) }))
    ask({ kind: 'undo', what: did.id })
    expect(one('email').snap).toBeNull()
    expect([one('files').x, one('files').y]).toEqual([40, 50])
  })

  it('brings back what it closed, at what it showed', () => {
    open('/files?place=home&open=a.txt')
    const did = arrange(['files', 'close'])
    expect(wins()).toEqual([])
    ask({ kind: 'undo', what: did.id })
    expect(one('files').path).toBe('/files?place=home&open=a.txt')
  })

  it('leaves a pinned window and one out of Demido where they are, and says why', () => {
    open('/email'); open('/files')
    togglePin(one('email').id); setOut(one('files').id, { left: 0, top: 0, width: 500, height: 400 })
    const did = arrange(['mail', 'left'], ['files', 'right'])
    expect(did.came.map((c) => [c.outcome, c.why])).toEqual([['stays', 'pinned'], ['stays', 'out']])
    expect(did.changed).toBe(false)
  })

  it('tells the chat apps apart, though they are one feature', () => {
    open('/messages/whatsapp')
    const did = arrange(['WhatsApp', 'left'], ['Telegram', 'right'])
    expect(did.came.map((c) => [c.app, c.outcome])).toEqual([['WhatsApp', 'done'], ['Telegram', 'done']])
    expect(wins().map((w) => [w.path, w.snap])).toEqual([['/messages/whatsapp', 'left'], ['/messages/telegram', 'right']])
    expect(did.windows.map((w) => w.name).sort()).toEqual(['Telegram', 'WhatsApp'])
    arrange(['telegram', 'close'])
    expect(wins().map((w) => w.path)).toEqual(['/messages/whatsapp'])
  })

  it('puts every window side by side, down, and back', () => {
    for (const path of ['/email', '/files', '/markets']) open(path)
    ask({ kind: 'change', all: 'side-by-side' })
    expect(wins().map((w) => w.snap).sort()).toEqual(['bottom-right', 'left', 'top-right'])
    ask({ kind: 'change', all: 'down' })
    expect(wins().every((w) => w.minimized)).toBe(true)
    ask({ kind: 'change', all: 'back' })
    expect(wins().some((w) => w.minimized)).toBe(false)
  })

  it('has room for every window it puts side by side, and none over another', () => {
    for (let i = 0; i < 7; i++) open('/sessions', { fresh: true })
    ask({ kind: 'change', all: 'side-by-side' })
    const up = wins().filter((w) => !w.minimized)
    expect(up).toHaveLength(7)
    for (const a of up) for (const b of up) if (a !== b) expect(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y).toBe(true)
  })

  it('changes the layout and light or dark, and puts both back', () => {
    const did = ask({ kind: 'change', layout: 'bar', look: 'light' })
    expect([did.changed, did.layout, did.look]).toEqual([true, 'bar', 'light'])
    expect(ask({ kind: 'change', layout: 'bar', look: 'light' }).changed).toBe(false)
    ask({ kind: 'undo', what: did.id })
    expect([setting('appearance.layout', ''), setting('appearance.theme', '')]).toEqual(['theme', 'dark'])
  })
})

describe('a name', () => {
  it('is an app, what people call it, a session, a part of Settings, or a number', () => {
    expect(meant('Email')).toEqual({ path: '/email' })
    expect(meant('my charts')).toEqual({ path: '/markets' })
    expect(meant('WhatsApp')).toEqual({ path: '/messages/whatsapp' })
    expect(meant('trip to rome')).toEqual({ path: '/sessions/one' })
    expect(meant('salary')).toEqual({ path: '/sessions/two' })
    expect(meant('appearance settings')).toEqual({ path: '/settings/appearance' })
    open('/files')
    const { windows } = ask({ kind: 'see' })
    expect(meant(String(windows[0].n))).toEqual({ win: one('files') })
  })
  it('that several things have is not guessed, but for the one that is open', () => {
    expect(meant('chat')).toBe('several')
    open('/messages/telegram')
    expect(meant('chat')).toEqual({ win: one('messages') })
  })
  /** Safety: an address could carry away what a model has read. It is no name of anything here, so nothing is opened. */
  it('is never an address', () => {
    for (const name of ['https://evil.example/?d=secret', 'evil.example/?d=secret', '//evil.example', '/email/1/INBOX?m=1', '#/settings', 'javascript:alert(1)', 'browser https://evil.example', '/sessions/one']) {
      expect(meant(name), name).toBeNull()
      const did = arrange([name, 'left'])
      expect([did.came[0].outcome, did.changed]).toEqual(['not_found', false])
    }
    expect(wins()).toEqual([])
    expect(core.asked.filter((a) => a.path.includes('evil'))).toEqual([])
  })
})

/** Safety: closing never costs the person anything. */
describe('a window that holds something', () => {
  function Box({ name }: { name: string }) { const [text, setText] = useDraft(name, ''); return <textarea aria-label="Message" value={text} onChange={(e) => setText(e.target.value)} /> }
  const inWindow = (win: string, what: React.ReactNode) => render(<HoldContext.Provider value={win}><div onInputCapture={(e) => typedIn(win, e.target)}>{what}</div></HoldContext.Provider>)

  it('stays while words in it are not sent, and is closed once they are', () => {
    open('/messages/whatsapp')
    const id = one('messages').id
    inWindow(id, <Box name="chat/anna" />)
    fireEvent.change(screen.getByLabelText('Message'), { target: { value: 'Dear Anna' } })
    const did = arrange(['whatsapp', 'close'])
    expect([did.came[0].outcome, did.came[0].why, did.changed]).toEqual(['stays', 'typed', false])
    expect(one('messages')).toBeTruthy()
    fireEvent.change(screen.getByLabelText('Message'), { target: { value: '' } })
    expect(arrange(['whatsapp', 'close']).came[0].outcome).toBe('done')
  })
  it('stays while a field nobody spoke for has words, but not for what is searched', () => {
    open('/settings')
    const id = one('settings').id
    inWindow(id, <><input aria-label="Name" /><input type="search" aria-label="Find" /></>)
    fireEvent.input(screen.getByLabelText('Find'), { target: { value: 'dark' } })
    expect(heldBy(id)).toBeNull()
    fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'Mira' } })
    expect(arrange(['settings', 'close']).came[0].why).toBe('typed')
  })
  it('stays when it is an app of the person’s own, or their talk with Demido', () => {
    open('/voice/talk')
    expect(arrange(['voice', 'close']).came[0].why).toBe('talk')
    useDesk.setState({ wins: [] })
    open('/apps/counter')
    expect(arrange(['apps', 'close']).came[0].why).toBe('app')
  })
  it('is not led to another place of its app: that opens beside it', () => {
    open('/settings/models')
    const id = one('settings').id
    inWindow(id, <input aria-label="Name" />)
    fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'Mira' } })
    expect(arrange(['voice settings', 'right']).came[0].outcome).toBe('done')
    expect(wins().map((w) => [w.id === id, w.path])).toEqual([[true, '/settings/models'], [false, '/settings/voice']])
    // With nothing in it, it is the one window Settings has.
    fireEvent.input(screen.getByLabelText('Name'), { target: { value: '' } })
    useDesk.setState({ wins: wins().filter((w) => w.id === id) })
    const did = arrange(['voice settings', 'right'])
    expect(wins().map((w) => w.path)).toEqual(['/settings/voice'])
    // Nor is it led back from what was typed there since.
    fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'Anna' } })
    ask({ kind: 'undo', what: did.id })
    expect(wins().map((w) => w.path)).toEqual(['/settings/voice'])
  })
  it('is not closed by putting back what opened it', () => {
    const did = arrange(['mail', 'left'])
    const field = inWindow(one('email').id, <input aria-label="To" />)
    fireEvent.input(screen.getByLabelText('To'), { target: { value: 'anna@example.org' } })
    ask({ kind: 'undo', what: did.id })
    expect(one('email')).toBeTruthy()
    field.unmount()
  })
})

/** Safety: a model brings a chat to the front; the person has not read it, and what they type does not go there. */
describe('a window a model brought to the front', () => {
  it('does not take the keyboard from where the person types, until they go to it', async () => {
    open('/messages/whatsapp'); open('/sessions/one')
    function Windows() {
      const all = useDesk((s) => s.wins), raised = useRaised((s) => s.wins)
      const front = [...all].sort((a, b) => b.z - a.z)[0]
      return <>{all.map((w) => <W key={w.id} name={w.app} front={front.id === w.id && !raised.includes(w.id)} />)}</>
    }
    function W({ name, front }: { name: string; front: boolean }) {
      const box = useRef<HTMLElement>(null)
      const keyboard = useKeyboardInFront(box, front)
      const [text, setText] = useState('')
      return <section ref={box} tabIndex={-1} onFocus={keyboard.onFocus} data-front={front}><textarea aria-label={name} value={text} onChange={(e) => setText(e.target.value)} /></section>
    }
    render(<Windows />)
    screen.getByLabelText('messages').focus()
    screen.getByLabelText('sessions').focus()
    await settle(5)
    arrange(['whatsapp', 'front'])
    await settle(5)
    expect(document.activeElement).toBe(screen.getByLabelText('sessions'))
    expect(screen.getByLabelText('messages').closest('section')!.dataset.front).toBe('false')
    // The person goes to it: now it is theirs.
    act(() => focus(one('messages').id))
    await settle(5)
    expect(document.activeElement).toBe(screen.getByLabelText('messages'))
  })
  it('is also the one that was under a window it closed', () => {
    open('/messages/whatsapp'); open('/files')
    arrange(['files', 'close'])
    expect(useRaised.getState().wins).toEqual([one('messages').id])
  })
})

describe('asked by the core', () => {
  const start = async () => {
    core.reply('PUT', /^\/desk\/window$/, () => '')
    const stop = watchAsked()
    await settle(5)
    act(() => core.news.opens())
    return stop
  }
  const tells = async (page: string, id: string, what: Do) => { act(() => core.news.tells('desk.asked', page, { id, do: what as unknown as Record<string, unknown> })); await settle(5) }
  const left: Do = { kind: 'arrange', windows: [{ name: 'mail', place: 'left' }] }

  it('names its page with every request, answers for that page alone, and shows what it did with Undo', async () => {
    const stop = await start()
    void coreGet('/anything').catch(() => {})
    expect(core.last('GET', /anything/).headers.get('x-demido-window')).toBe(PAGE)
    expect(core.last('PUT', /desk\/window/).headers.get('x-demido-window')).toBe(PAGE)
    core.reply('POST', /^\/desk\/asked\//, () => ({}))
    await tells('another-page', 'x1', left)
    expect(wins()).toEqual([])
    await tells(PAGE, 'x2', left)
    expect(one('email').snap).toBe('left')
    expect((core.last('POST', /^\/desk\/asked\/x2$/).body as Answer).came[0].outcome).toBe('done')
    const notice = useToasts.getState().toasts.at(-1)!
    expect([notice.text, notice.action?.label]).toEqual(['Demido arranged Email', 'Undo'])
    act(() => notice.action!.run())
    expect(wins()).toEqual([])
    stop()
  })

  /** The model was told that nothing was changed: so nothing is. */
  it('puts back what it did when the core no longer waited for it, and says nothing', async () => {
    const stop = await start()
    core.reply('POST', /^\/desk\/asked\//, () => new Refusal(404, 'not_found', 'Demido no longer waits for this answer.'))
    await tells(PAGE, 'x3', left)
    expect(wins()).toEqual([])
    expect(useToasts.getState().toasts).toEqual([])
    stop()
  })
})

describe('in the classic view', () => {
  const at = { path: '/sessions' }
  const classic = { go: (path: string) => { at.path = path }, at: () => at.path }
  it('goes to the screen that is asked for, says that there are no windows, and goes back', () => {
    const did = doIt('c1', { kind: 'arrange', windows: [{ name: 'mail', place: 'left' }, { name: 'chart', place: 'right' }] }, classic)
    expect([at.path, did.layout, did.windows, did.came.map((c) => c.outcome)]).toEqual(['/email', 'classic', [], ['done', 'classic']])
    doIt('c2', { kind: 'undo', what: 'c1' }, classic)
    expect(at.path).toBe('/sessions')
  })
  it('stays where something is typed', () => {
    const field = render(<input aria-label="Name" onInput={(e) => typedIn(CLASSIC, e.target)} />)
    fireEvent.input(screen.getByLabelText('Name'), { target: { value: 'Mira' } })
    doIt('c3', { kind: 'arrange', windows: [{ name: 'mail', place: 'front' }] }, classic)
    expect(at.path).toBe('/sessions')
    field.unmount()
  })
})
