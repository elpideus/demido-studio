/* Everything is a window (DECISIONS I45): where a new one goes and what is remembered of it, and what opens in one without
   being an app: a picture, a file, a chart, a call. */
import { useState } from 'react'
import { beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { FileText, ScrollText } from 'lucide-react'
import { heldBy, HoldContext } from '@/data/holds'
import { doIt } from '@/desktop/asked'
import { Desktop } from '@/desktop/Desktop'
import { close, focus, minimize, moveTo, open, reshape, setArea, snap, togglePin, useDesk, useViews } from '@/desktop/store'
import { showFile, showSeen, type Seen } from '@/desktop/viewers'
import { OwnWindow, show, ViewsOver } from '@/desktop/views'
import { CallWindow } from '@/features/messages/call-window'
import { TooltipProvider } from '@/ui'
import { FakeCore, settle } from './fake-core'

let core: FakeCore
const wins = () => useDesk.getState().wins
const at = (id: string) => { const w = wins().find((x) => x.id === id)!; return [w.x, w.y, w.w, w.h] }
const win = (name: RegExp | string) => screen.getByRole('region', { name })

beforeEach(() => {
  core = new FakeCore()
  useDesk.setState({ wins: [], kinds: {}, area: { w: 1600, h: 1000 }, ready: true })
  useViews.setState({}, true)
})

describe('a new window', () => {
  it('opens where the last of its kind was left, and as large', () => {
    const id = open('/files')!
    reshape(id, { x: 300, y: 120, w: 700, h: 500 })
    moveTo(id, 340, 140)
    close(id)
    open('/email')
    expect(at(open('/files')!)).toEqual([340, 140, 700, 500])
    // Each chat service is a kind of its own.
    reshape(open('/messages/whatsapp')!, { x: 10, y: 20, w: 600, h: 610 })
    expect(at(open('/messages/telegram')!)).not.toEqual([10, 20, 600, 610])
  })

  it('is never exactly over another, however many there are', () => {
    reshape(open('/sessions/a')!, { x: 600, y: 300, w: 900, h: 640 })
    for (let n = 0; n < 9; n++) open(`/sessions/${n}`)
    const places = wins().map((w) => `${w.x} ${w.y}`)
    expect(new Set(places).size).toBe(10)
    for (const w of wins()) expect(w.x >= 0 && w.y >= 0 && w.x + w.w <= 1600 && w.y + w.h <= 1000).toBe(true)
  })

  it('is maximized as the last one was, but for a second one beside it', () => {
    const id = open('/files')!
    snap(id, 'max'); close(id)
    const again = open('/files')!
    expect(wins().find((w) => w.id === again)!.snap).toBe('max')
    const second = open('/files', { fresh: true })
    expect(wins().find((w) => w.id === second)!.snap).toBeNull()
  })

  it('fits a smaller desktop than the one it was left on', () => {
    const id = open('/files')!
    reshape(id, { x: 800, y: 300, w: 780, h: 640 }); close(id)
    act(() => setArea(1200, 660))
    const [x, y, w, h] = at(open('/files')!)
    expect(x! + w! <= 1200 && y! + h! <= 660).toBe(true)
  })
})

describe('what is shown from an app', () => {
  const all: Seen[] = ['a', 'b', 'c'].map((src, n) => ({ src, kind: 'image', who: 'Xenia', when: `at 0${n}:00` }))

  /** The whole desktop, on a screen of 1600 by 1000. */
  async function desktop() {
    Object.defineProperties(HTMLElement.prototype, { clientWidth: { configurable: true, get: () => 1600 }, clientHeight: { configurable: true, get: () => 1000 } })
    core.reply('GET', /^\/desktop\//, () => ({ layout: null }))
    useDesk.setState({ ready: false })
    window.location.hash = '#/files'
    render(<Desktop />)
    await settle(20)
  }

  it('is a window like every other: a picture, the next one with the arrows, closed with Escape', async () => {
    await desktop()
    const from = wins().find((w) => w.app === 'files')!.id
    act(() => showSeen(all[1]!, all, from))
    const one = win('Xenia · at 01:00')
    expect(within(one).getByText('2 of 3')).toBeTruthy()
    for (const name of ['Minimize', 'Maximize', 'Pin', 'Out of Demido', 'Close']) expect(within(one).getByRole('button', { name }), name).toBeTruthy()
    await settle(20)
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowRight' })
    expect(win('Xenia · at 02:00').querySelector('img')!.getAttribute('src')).toBe('c')
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowRight' })
    expect(win('Xenia · at 02:00')).toBeTruthy()
    // It stays when the window it was opened from is closed.
    act(() => close(from))
    expect(win('Xenia · at 02:00')).toBeTruthy()
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' })
    expect(wins()).toEqual([])
  })

  it('shows the next picture in the same window, but leaves one that was pinned', () => {
    showSeen(all[0]!, all, 'x')
    showSeen(all[1]!, all, 'x')
    expect(wins()).toHaveLength(1)
    togglePin(wins()[0]!.id)
    showSeen(all[2]!, all, 'x')
    expect(wins()).toHaveLength(2)
  })

  it('has a window for each file, once, and none of them is kept for the next start', async () => {
    await desktop()
    const from = wins()[0]!.id
    core.reply('GET', /^x\/.*txt/, () => 'Hello there')
    act(() => showFile({ url: 'x/a.txt', name: 'a.txt', look: 'text' }, from))
    act(() => showFile({ url: 'x/b.txt', name: 'b.txt', look: 'text' }, from))
    act(() => showFile({ url: 'x/a.txt', name: 'a.txt', look: 'text' }, from))
    expect(wins().filter((w) => w.view)).toHaveLength(2)
    await settle(20)
    expect(win('a.txt').textContent).toContain('Hello there')
    await settle(500)
    const kept = core.asked.filter((a) => a.method === 'PUT' && a.path.startsWith('/desktop/')).at(-1)!.body as { layout: { wins: { app: string }[] } }
    expect(kept.layout.wins.map((w) => w.app)).toEqual(['files'])
  })

  it('is over the screen in the classic view, which has no windows', async () => {
    render(<TooltipProvider><ViewsOver /></TooltipProvider>)
    act(() => { show({ kind: 'text', title: 'What it printed', icon: ScrollText, body: <p>ready</p> }, 'log', 'classic') })
    expect(screen.getByRole('dialog', { name: 'What it printed' }).textContent).toContain('ready')
    expect(wins()).toEqual([])
    fireEvent.click(screen.getByRole('button', { name: 'Close' }))
    await settle(20)
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('is there for as long as its owner draws it, and shows what changes', async () => {
    await desktop()
    let next!: (n: number) => void
    function Owner() {
      const [n, setN] = useState(1)
      next = setN
      return n < 3 ? <OwnWindow name="steps" kind="text" title={`Step ${n}`} icon={ScrollText} body={<p>now {n}</p>} onClose={() => setN(3)} /> : null
    }
    render(<Owner />)
    expect(win('Step 1').textContent).toContain('now 1')
    act(() => next(2))
    expect(win('Step 2').textContent).toContain('now 2')
    act(() => close(wins().find((w) => w.view)!.id))
    expect(screen.queryByRole('region', { name: /Step/ })).toBeNull()
  })
})

describe('a call that goes on', () => {
  it('is a window nobody but the person ends: closing puts it down, its card stays, and a model is told why', async () => {
    render(<TooltipProvider><CallWindow name="Anna" service="whatsapp" video={null} card={(more) => <div className="call">Anna 00:12 <button type="button">Hang up</button>{more}</div>} /></TooltipProvider>)
    const call = () => wins().find((w) => w.view?.kind === 'call')!
    // What is in it, drawn as its window draws it.
    render(<HoldContext.Provider value={call().id}>{useViews.getState()[call().id]!.body}</HoldContext.Provider>)
    expect(heldBy(call().id)).toBe('call')
    act(() => close(call().id))
    expect(call().minimized).toBe(true)
    fireEvent.click(screen.getByRole('button', { name: 'Show the call' }))
    expect(call().minimized).toBe(false)
    expect(screen.queryByRole('button', { name: 'Show the call' })).toBeNull()
    // Wholly behind another it would be a call with no sign of it: its card is there, until some of it can be seen.
    act(() => useDesk.setState((s) => ({ wins: [...s.wins, { ...call(), id: 'big', view: undefined, path: '/files', x: 0, y: 0, w: 5000, h: 5000, z: 900 }] })))
    fireEvent.click(screen.getByRole('button', { name: 'Show the call' }))
    expect(screen.queryByRole('button', { name: 'Show the call' })).toBeNull()
    act(() => useDesk.setState((s) => ({ wins: s.wins.map((w) => (w.id === 'big' ? { ...w, z: 9000, x: call().x + 40 } : w)) })))
    expect(screen.queryByRole('button', { name: 'Show the call' })).toBeNull()
    act(() => useDesk.setState((s) => ({ wins: s.wins.filter((w) => w.id !== 'big') })))
    const said = doIt('c1', { kind: 'arrange', windows: [{ name: String(doIt('c0', { kind: 'see' }).windows[0]!.n), place: 'close' }] })
    expect(said.came).toMatchObject([{ app: 'Call', outcome: 'stays', why: 'call' }])
  })
})

describe('a model', () => {
  it('is told what kind of thing is shown, never whose or which', () => {
    showFile({ url: 'x/divorce.pdf', name: 'Divorce papers.pdf', look: 'pdf', icon: FileText }, null)
    const said = doIt('m1', { kind: 'see' })
    expect(said.windows.map((w) => [w.app, w.name, w.title])).toEqual([['view', 'File', null]])
    expect(JSON.stringify(said)).not.toContain('Divorce')
  })

  it('closes one, and one press brings it back with what it showed', () => {
    showFile({ url: 'x/a.txt', name: 'a.txt', look: 'text' }, null)
    const [n] = doIt('m2', { kind: 'see' }).windows.map((w) => w.n)
    doIt('m3', { kind: 'arrange', windows: [{ name: String(n), place: 'close' }] })
    expect(wins()).toEqual([])
    doIt('m4', { kind: 'undo', what: 'm3' })
    expect(useViews.getState()[wins()[0]!.id]!.title).toBe('a.txt')
  })
})

it('a picture that was put down comes back from the dock after the app’s own windows', () => {
  const app = open('/files')!
  showSeen({ src: 'a', kind: 'image' }, [], app)
  const shown = wins().find((w) => w.view)!
  expect(shown.view!.of).toBe('files')
  minimize(shown.id); focus(app)
  expect(wins().find((w) => w.id === shown.id)!.minimized).toBe(true)
})
