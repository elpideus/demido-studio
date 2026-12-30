/* The small parts every screen uses: menus and dialogs and where the keyboard goes, one of a few, a day and a time, an edge
   between two parts, the colour of a name. */
import { useState } from 'react'
// @ts-expect-error The window has no use for Node's types; this test reads a style as it is written.
import { readFileSync } from 'node:fs'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { useSettings } from '@/data/settings'
import { Button, Dialog, Menu, MenuAt, Segmented, TooltipProvider, type MenuPlace } from '@/ui'
import { DateField, dayFrom, TimeField, timeFrom } from '@/ui/date'
import { byKey } from '@/ui/keys'
import { hueOf } from '@/ui/list'
import { Edge } from '@/ui/room'
import { FakeCore, settle } from './fake-core'

const press = (el: HTMLElement) => act(async () => { fireEvent.pointerDown(el, { button: 0 }); fireEvent.mouseDown(el, { button: 0 }); fireEvent.pointerUp(el, { button: 0 }); fireEvent.mouseUp(el, { button: 0 }); fireEvent.click(el, { button: 0, detail: 1 }) })
const show = (it: React.ReactNode) => render(<TooltipProvider>{it}</TooltipProvider>)
const key = (k: string, more = {}) => act(async () => { fireEvent.keyDown(document.activeElement!, { key: k, ...more }) })
beforeEach(() => { new FakeCore(); useSettings.setState({ own: {} }) })
afterEach(() => { vi.restoreAllMocks(); vi.useRealTimers() })

describe('a menu opened by code', () => {
  function Asked({ keyed }: { keyed?: boolean }) {
    const [at, setAt] = useState<MenuPlace | null>(null)
    return <><button type="button" onClick={() => setAt({ x: 5, y: 5, keyed })}>Row</button><MenuAt at={at} onClose={() => setAt(null)} items={[{ kind: 'label', label: 'With it' }, { label: 'Gone', disabled: true }, { label: 'Open' }, { label: 'Delete' }]} /></>
  }
  it('has its first entry ready when it was asked for by the keyboard, and not when it was pressed', async () => {
    show(<Asked keyed />)
    await press(screen.getByText('Row')); await settle(60)
    expect(document.activeElement).toBe(screen.getByRole('menuitem', { name: 'Open' }))
  })
  it('has none ready when it was pressed', async () => {
    show(<Asked />)
    await press(screen.getByText('Row')); await settle(60)
    expect(document.activeElement?.getAttribute('role')).not.toBe('menuitem')
  })
  it('knows a right click of the menu key from one of the mouse, wherever the browser says it was', () => {
    const said: boolean[] = []
    render(<button type="button" onContextMenu={(e) => said.push(byKey(e))} onClick={(e) => said.push(byKey(e))}>Row</button>)
    const row = screen.getByText('Row')
    fireEvent.contextMenu(row, { button: 2, clientX: 9, clientY: 9 }); fireEvent.contextMenu(row, { button: 0, clientX: 9, clientY: 9 }); fireEvent.click(row, { detail: 1 }); fireEvent.click(row, { detail: 0 })
    expect(said).toEqual([false, true, false, true])
  })
})

describe('a dialog', () => {
  function Asks() {
    const [open, setOpen] = useState(false)
    return (
      <>
        <button type="button" onClick={() => setOpen(true)}>Rename</button>
        <Menu trigger={<Button>More</Button>} items={[{ label: 'Rename…', onSelect: () => setOpen(true) }]} />
        {open && <Dialog open onOpenChange={setOpen} title="A new name" actions={<Button onClick={() => setOpen(false)}>Cancel</Button>}><input autoFocus aria-label="Name" />{false}</Dialog>}
      </>
    )
  }
  it('gives the keyboard back to the button it was opened from, though a box in it took it at once', async () => {
    show(<Asks />)
    screen.getByText('Rename').focus()
    await press(screen.getByText('Rename')); await settle(60)
    expect(document.activeElement).toBe(screen.getByLabelText('Name'))
    await press(screen.getByText('Cancel')); await settle(60)
    expect(document.activeElement).toBe(screen.getByText('Rename'))
  })
  it.each([['the pointer', () => press(screen.getByText('More'))], ['the keyboard', () => key('ArrowDown')]])('gives it back to the button of the menu it was opened from with %s', async (_, openIt) => {
    show(<Asks />)
    screen.getByText('More').focus()
    await openIt(); await settle(60)
    const entry = await screen.findByRole('menuitem', { name: 'Rename…' })
    act(() => entry.focus())
    await press(entry); await settle(60)
    expect(document.activeElement).toBe(screen.getByLabelText('Name'))
    await key('Escape'); await settle(60)
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(document.activeElement).toBe(screen.getByText('More'))
  })
  it('has one place for all that is asked in it, and none where nothing is', () => {
    const { rerender } = show(<Dialog open onOpenChange={() => {}} title="Two things"><p>One</p><p>Two</p></Dialog>)
    expect(document.querySelector('.d-dialog__body')?.childElementCount).toBe(2)
    rerender(<TooltipProvider><Dialog open onOpenChange={() => {}} title="Nothing">{false}</Dialog></TooltipProvider>)
    expect(document.querySelector('.d-dialog__body')).toBeNull()
  })
  it('is moved by its title, never out of reach, and put back by a double press', async () => {
    const { rerender } = show(<Dialog open onOpenChange={() => {}} title="Move me">{false}</Dialog>)
    const box = screen.getByRole('dialog'), title = screen.getByText('Move me')
    const page = document.documentElement
    vi.spyOn(page, 'clientWidth', 'get').mockReturnValue(1000); vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(800)
    vi.spyOn(box, 'offsetWidth', 'get').mockReturnValue(400); vi.spyOn(box, 'offsetHeight', 'get').mockReturnValue(300)
    title.setPointerCapture = () => {}
    const at = () => [box.style.getPropertyValue('--moved-x'), box.style.getPropertyValue('--moved-y')]
    const drag = (x: number, y: number) => {
      fireEvent.pointerDown(title, { button: 0, pointerId: 1, clientX: 500, clientY: 260 })
      fireEvent.pointerMove(title, { pointerId: 1, clientX: 500 + x, clientY: 260 + y })
      fireEvent.pointerUp(title, { pointerId: 1 })
    }
    // A press on it leaves the keyboard where it is.
    expect(fireEvent.mouseDown(title, { button: 0 })).toBe(false)
    drag(2, 1); expect(at()).toEqual(['', ''])
    drag(120, 40); expect(at()).toEqual(['120px', '40px'])
    // On from where it is, and let go: the pointer moves on alone.
    drag(-20, 10); expect(at()).toEqual(['100px', '50px'])
    fireEvent.pointerMove(title, { pointerId: 1, clientX: 0, clientY: 0 }); expect(at()).toEqual(['100px', '50px'])
    drag(5000, 5000); expect(at()).toEqual(['604px', '494px'])
    drag(-9000, -9000); expect(at()).toEqual(['-604px', '-250px'])
    vi.spyOn(page, 'clientWidth', 'get').mockReturnValue(600); fireEvent(window, new Event('resize')); expect(at()).toEqual(['-404px', '-250px'])
    fireEvent.doubleClick(title); expect(at()).toEqual(['0px', '0px'])
    // One as large as the page has nowhere to go.
    rerender(<TooltipProvider><Dialog full open onOpenChange={() => {}} title="Move me">{false}</Dialog></TooltipProvider>)
    drag(50, 50); expect(at()).toEqual(['0px', '0px'])
  })
})

describe('one of a few', () => {
  const Of = ({ say }: { say?: (v: string) => void }) => {
    const [v, set] = useState('week')
    return <div style={{ display: 'flex' }}><Segmented small label="How far" value={v} onChange={(x) => { set(x); say?.(x) }} options={[{ value: 'day', label: 'A day' }, { value: 'week', label: 'A week' }, { value: 'year', label: 'A year' }]} /></div>
  }
  it('stands side by side where there is room', () => {
    show(<Of />)
    expect(screen.getByRole('radiogroup', { name: 'How far' })).toBeTruthy()
    expect(screen.queryByRole('button')).toBeNull()
  })
  it('is a menu behind the chosen one where its words have no room, and side by side again after', async () => {
    let room = 80
    const tell: ((seen: unknown[]) => void)[] = []
    vi.stubGlobal('ResizeObserver', class { constructor(f: (seen: unknown[]) => void) { tell.push(f) } observe() {} unobserve() {} disconnect() {} })
    vi.spyOn(Element.prototype, 'clientWidth', 'get').mockImplementation(() => room)
    // Side by side the words need 200; as a menu they always fit.
    vi.spyOn(Element.prototype, 'scrollWidth', 'get').mockImplementation(function (this: Element) { return this.closest('[data-menu]') ? room : Math.max(room, 200) })
    const said: string[] = []
    show(<Of say={(v) => said.push(v)} />)
    const button = screen.getByRole('button', { name: 'How far: A week' })
    await press(button); await settle(30)
    expect(screen.getByRole('menuitemcheckbox', { name: 'A week' }).getAttribute('aria-checked')).toBe('true')
    await press(screen.getByRole('menuitemcheckbox', { name: 'A year' })); await settle(30)
    expect(said).toEqual(['year'])
    expect(screen.getByRole('button', { name: 'How far: A year' })).toBeTruthy()
    room = 300
    act(() => tell.forEach((f) => f([])))
    expect(screen.queryByRole('button')).toBeNull()
    vi.unstubAllGlobals()
  })
})

describe('a day and a time as they are typed', () => {
  const day = (y: number, m: number, d: number) => new Date(y, m - 1, d).getTime()
  const now = day(2026, 12, 29)
  it('has the day before the month, however it is written', () => {
    for (const t of ['26 Dec 2026', '26 december 2026', '26.12.2026', '26/12/26', '26-12', '26. 12.', ' 2026-12-26 ', '26Dec']) expect([t, dayFrom(t, now)]).toEqual([t, day(2026, 12, 26)])
    expect(dayFrom('3 Sept 1987', now)).toBe(day(1987, 9, 3))
    expect(dayFrom('3/4/87', now)).toBe(day(1987, 4, 3))
  })
  it('is none where there is no such day', () => {
    for (const t of ['', '26', '2612', '12/26/2026', '31 Apr', '29 Feb 2027', '26 Dec 2', 'soon', '26 Foo 2026']) expect([t, dayFrom(t, now)]).toEqual([t, null])
  })
  it('is by 24 hours', () => {
    expect(['9', '930', '9.30', '09:30', '21h05', '0:00', '24:00', '9:60', '9:3', 'nine', ''].map(timeFrom)).toEqual(['09:00', '09:30', '09:30', '09:30', '21:05', '00:00', '', '', '', '', ''])
  })
})

describe('a field for a day and a time', () => {
  const noon = new Date(2026, 11, 29, 12)
  const said: (number | null)[] = []
  function At({ first = new Date(2026, 11, 26, 14, 5).getTime() as number | null, ...rest }: { first?: number | null; time?: boolean; min?: number; max?: number; disabled?: boolean }) {
    const [at, set] = useState<number | null>(first)
    return <><label htmlFor="when">When</label><DateField id="when" at={at} onChange={(v) => { said.push(v); set(v) }} {...rest} /></>
  }
  const box = () => screen.getByLabelText<HTMLInputElement>('When'), hour = () => screen.getByLabelText<HTMLInputElement>('Time')
  const type = (el: HTMLElement, value: string) => { el.focus(); fireEvent.change(el, { target: { value } }) }
  const open = async () => { await press(screen.getByRole('button', { name: /^Choose the day/ })); await settle(60) }
  const on = () => document.activeElement?.getAttribute('aria-label')
  beforeEach(() => { said.length = 0; vi.useFakeTimers({ toFake: ['Date'], now: noon }) })

  it('is written our way, and says what is typed at once', () => {
    show(<At time />)
    expect([box().value, hour().value]).toEqual(['26 Dec 2026', '14:05'])
    type(box(), '3.1.2027')
    expect(said).toEqual([new Date(2027, 0, 3, 14, 5).getTime()])
    expect(box().value).toBe('3.1.2027')
    fireEvent.blur(box())
    expect(box().value).toBe('3 Jan 2027')
    type(hour(), '930'); fireEvent.blur(hour())
    expect([said.at(-1), hour().value]).toEqual([new Date(2027, 0, 3, 9, 30).getTime(), '09:30'])
  })
  it('says that what is typed is no day, marks it once it is left, and keeps the time', () => {
    show(<At time />)
    type(box(), 'soon')
    expect([said.at(-1), box().getAttribute('aria-invalid')]).toEqual([null, null])
    fireEvent.blur(box())
    expect([box().value, box().getAttribute('aria-invalid'), hour().value]).toEqual(['soon', 'true', '14:05'])
    type(box(), '27 Dec')
    expect(said.at(-1)).toBe(new Date(2026, 11, 27, 14, 5).getTime())
  })
  it('goes back to what it was where its screen keeps the last day', () => {
    show(<DateField label="Due" at={new Date(2026, 11, 26).getTime()} onChange={() => {}} />)
    const due = screen.getByLabelText<HTMLInputElement>('Due')
    type(due, 'soon'); fireEvent.blur(due)
    expect(due.value).toBe('26 Dec 2026')
  })
  it('opens a month at its day, with the keys of a date picker', async () => {
    show(<At />)
    await open()
    expect(screen.getByRole('dialog', { name: 'Choose the day' })).toBeTruthy()
    expect(within(screen.getByRole('grid', { name: 'December 2026' })).getAllByRole('columnheader').map((h) => h.textContent)).toEqual(['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'])
    expect(on()).toBe('Saturday 26 December, chosen')
    for (const [k, to] of [['ArrowRight', 'Sunday 27 December'], ['ArrowDown', 'Sunday 3 January 2027'], ['Home', 'Yesterday, 28 Dec 2026'], ['End', 'Sunday 3 January 2027'], ['ArrowUp', 'Sunday 27 December'], ['ArrowLeft', 'Saturday 26 December, chosen'], ['PageDown', 'Tuesday 26 January 2027'], ['PageUp', 'Saturday 26 December, chosen']] as const) {
      await key(k)
      expect([k, on()]).toEqual([k, to])
    }
    await key('PageDown', { shiftKey: true })
    expect(on()).toBe('Sunday 26 December 2027')
    await press(document.activeElement as HTMLElement); await settle(60)
    expect(said).toEqual([new Date(2027, 11, 26).getTime()])
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /^Choose the day/ }))
  })
  it('shuts its month with Escape, and not the dialog it stands in', async () => {
    show(<Dialog open onOpenChange={() => said.push(0)} title="Go to a date"><At /></Dialog>)
    await open()
    await key('Escape'); await settle(60)
    expect(screen.queryByRole('grid')).toBeNull()
    expect(screen.getByRole('dialog', { name: 'Go to a date' })).toBeTruthy()
    expect(said).toEqual([])
    expect(document.activeElement).toBe(screen.getByRole('button', { name: /^Choose the day/ }))
  })
  it('goes from the 31st to the last day of a shorter month', async () => {
    show(<At first={new Date(2027, 0, 31).getTime()} />)
    await open()
    await key('PageDown')
    expect(on()).toBe('Sunday 28 February 2027')
  })
  it('offers now and tomorrow morning, and no day outside of its bounds', async () => {
    show(<At time min={noon.getTime() + 60_000} max={new Date(2026, 11, 31, 23).getTime()} />)
    await open()
    expect(screen.queryByRole('button', { name: 'Now' })).toBeNull()
    await press(screen.getByRole('button', { name: 'Saturday 26 December, chosen' }))
    expect(said).toEqual([])
    await press(screen.getByRole('button', { name: /^Tomorrow, 30 Dec/ })); await settle(60)
    expect(said).toEqual([new Date(2026, 11, 30, 14, 5).getTime()])
    await open()
    await press(screen.getByRole('button', { name: 'Tomorrow morning' }))
    expect(said.at(-1)).toBe(new Date(2026, 11, 30, 9).getTime())
  })
  it('is shut where it may not be changed', () => {
    show(<At time disabled />)
    expect([box().disabled, hour().disabled, screen.getByRole<HTMLButtonElement>('button').disabled]).toEqual([true, true, true])
  })
  it('a time goes by an hour or by five minutes with the arrows', () => {
    const times: string[] = []
    function T() { const [t, set] = useState('23:58'); return <TimeField value={t} onChange={(v) => { times.push(v); set(v) }} /> }
    show(<T />)
    const el = hour()
    el.focus(); el.setSelectionRange(1, 1)
    fireEvent.keyDown(el, { key: 'ArrowUp' })
    expect(el.selectionStart).toBe(1)
    el.setSelectionRange(4, 4)
    fireEvent.keyDown(el, { key: 'ArrowUp' }); fireEvent.keyDown(el, { key: 'ArrowDown' })
    expect(times).toEqual(['00:58', '01:03', '00:58'])
  })
})

describe('an edge between two parts, one above the other', () => {
  it('is moved by the keyboard and the pointer within its bounds, is kept, and goes back with a double press', () => {
    show(<div className="around"><div><Edge side="top" saved="ui.height.test" sets="--test" on=".around" least={10} most={40} usual={20} label="Height" /></div></div>)
    const edge = screen.getByRole('separator', { name: 'Height' })
    const kept = () => useSettings.getState().own['ui.height.test']
    expect([edge.getAttribute('aria-orientation'), edge.getAttribute('aria-valuenow')]).toEqual(['horizontal', '20'])
    fireEvent.keyDown(edge, { key: 'End' }); expect(kept()).toBe(40)
    fireEvent.keyDown(edge, { key: 'Home' }); expect(kept()).toBe(10)
    fireEvent.keyDown(edge, { key: 'ArrowUp' }); expect(kept()).toBeGreaterThan(10)
    fireEvent.doubleClick(edge); expect(kept()).toBeUndefined()
  })
})

describe('the colour of a name', () => {
  it('is always the same, and well apart for ids that count up', () => {
    expect(hueOf('Anna Keller')).toBe(hueOf('Anna Keller'))
    for (const of of [(i: number) => `user-${i}`, (i: number) => `Anna ${String.fromCodePoint(0x4e00 + i)}`]) {
      const sixths = Array(6).fill(0)
      for (let i = 0; i < 300; i++) sixths[Math.floor(hueOf(of(i)) / 60)]++
      // Fifty each, were it perfect.
      for (const n of sixths) expect(n).toBeGreaterThan(30)
    }
  })
  it('leaves its letters readable at every hue, by day and by night', () => {
    const css: string = readFileSync('../../brand/css/components/list.css', 'utf8')
    const shades = (what: string) => [...new RegExp(`\\n    ${what}: light-dark\\(oklch\\(([\\d.]+) ([\\d.]+) var\\(--_hue\\)\\), oklch\\(([\\d.]+) ([\\d.]+) var\\(--_hue\\)\\)\\)`).exec(css)!].slice(1).map(Number)
    const back = shades('background'), ink = shades('color')
    for (const theme of [0, 2]) for (let hue = 0; hue < 360; hue += 5) expect(contrast([ink[theme]!, ink[theme + 1]!, hue], [back[theme]!, back[theme + 1]!, hue])).toBeGreaterThan(4.5)
  })
})

/** The contrast of two colours written as oklch, by the measure of WCAG. */
function contrast(...pair: [number, number, number][]): number {
  const [a, b] = pair.map(([L, C, h]) => {
    const x = C * Math.cos((h * Math.PI) / 180), y = C * Math.sin((h * Math.PI) / 180)
    const l = (L + 0.3963377774 * x + 0.2158037573 * y) ** 3, m = (L - 0.1055613458 * x - 0.0638541728 * y) ** 3, s = (L - 0.0894841775 * x - 1.291485548 * y) ** 3
    const in01 = (n: number) => Math.min(1, Math.max(0, n))
    return 0.2126 * in01(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s) + 0.7152 * in01(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s) + 0.0722 * in01(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s)
  }) as [number, number]
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
}
