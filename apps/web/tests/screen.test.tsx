/* A screen's frame and its lists: which columns show, the way back in a narrow window, the edges between columns, the one
   search box, and what can be done with a thing in a list. */
import { createRef, useState } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { Box, HardDrive } from 'lucide-react'
import { useSettings } from '@/data/settings'
import { TooltipProvider } from '@/ui'
import { Face, Fact, FactList, Find, Fold, Group, List, Place, Row, Unread } from '@/ui/list'
import { FrameContext, Main, Mid, Screen, Side, sizeOf, useScreen, type Beside } from '@/ui/screen'
import { AskBeside } from '@/features/sessions/ask-beside'
import { FakeCore } from './fake-core'

let width = 1300
const press = (el: HTMLElement) => act(async () => { fireEvent.pointerDown(el, { button: 0 }); fireEvent.mouseDown(el, { button: 0 }); fireEvent.pointerUp(el, { button: 0 }); fireEvent.mouseUp(el, { button: 0 }); fireEvent.click(el, { button: 0, detail: 1 }) })
beforeEach(() => {
  new FakeCore()
  width = 1300
  useSettings.setState({ own: {} })
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockImplementation(() => width)
  vi.spyOn(Element.prototype, 'getClientRects').mockReturnValue([{}] as unknown as DOMRectList)
})

const renamed = vi.fn()
function Models({ details = true }: { details?: boolean }) {
  const [at, go] = useState('Qwen')
  const [text, say] = useState('')
  const [sees, see] = useState(false)
  return (
    <Screen name="models" place={at} details={details ? <Fold id="facts" title="Facts"><FactList><Fact name="Context">32,768 tokens</Fact></FactList></Fold> : undefined}>
      <Side icon={Box} title="Models" find={<Find value={text} onChange={say} label="Search models" filters={[{ id: 's', label: 'See pictures', on: sees, toggle: () => see(!sees) }]} onClear={() => see(false)} />}>
        <List label="Models">
          <Place icon={HardDrive} name="On this computer" count={2} current opens={false} />
          <Group label="Here" fold="here">
            {['Qwen', 'Gemma', 'Granite'].filter((n) => n.toLowerCase().includes(text.toLowerCase())).map((n) => <Row key={n} title={n} sub="4 GB" current={n === at} onSelect={() => go(n)} menu={[{ label: 'Rename…', onSelect: () => renamed(n) }]} />)}
          </Group>
        </List>
      </Side>
      <Main title={at} actions={<button type="button">New session</button>}><p>About {at}</p></Main>
    </Screen>
  )
}
const show = (it: React.ReactNode, frame: React.ComponentProps<typeof FrameContext>['value'] = null) => render(<MemoryRouter><TooltipProvider><FrameContext.Provider value={frame}>{it}</FrameContext.Provider></TooltipProvider></MemoryRouter>)
const scr = () => document.querySelector<HTMLElement>('.scr')!

describe('a screen', () => {
  it('is as wide as its window, in the measure of its letters', () => {
    expect([sizeOf(500, 16), sizeOf(900, 16), sizeOf(1200, 16), sizeOf(1200, 20)]).toEqual(['narrow', 'medium', 'wide', 'medium'])
  })

  it('takes the place of the window\'s bar for as long as it is shown', () => {
    let claims = 0
    const frame = { claim: () => { claims++; return () => { claims-- } }, menu: [{ label: 'Maximize' }] }
    const { unmount } = show(<Models />, frame)
    expect(claims).toBe(1)
    unmount()
    expect(claims).toBe(0)
  })

  it('has what can be done with the window behind the app\'s name', async () => {
    const max = vi.fn()
    show(<Models />, { claim: () => () => {}, menu: [{ label: 'Maximize', onSelect: max }] })
    await press(screen.getByRole('button', { name: 'Models: what to do with this window' }))
    await press(await screen.findByRole('menuitem', { name: 'Maximize' }))
    expect(max).toHaveBeenCalledOnce()
  })

  it('shows one column at a time in a narrow window, with a way back', async () => {
    width = 500
    show(<Models />)
    expect(scr().dataset).toMatchObject({ size: 'narrow' })
    expect(scr().hasAttribute('data-list')).toBe(false)
    await press(screen.getByRole('button', { name: 'Back to the list' }))
    expect(scr().hasAttribute('data-list')).toBe(true)
    // A place that only changes the list stays in it; a thing opens.
    await press(screen.getByRole('button', { name: /On this computer/ }))
    expect(scr().hasAttribute('data-list')).toBe(true)
    await press(screen.getByRole('button', { name: /^Gemma/ }))
    expect(scr().hasAttribute('data-list')).toBe(false)
    expect(screen.getByRole('heading', { name: 'Gemma' })).toBeTruthy()
  })

  it('goes back to what is open already, when that is pressed again', async () => {
    width = 500
    show(<Models />)
    await press(screen.getByRole('button', { name: 'Back to the list' }))
    await press(screen.getByRole('button', { name: /^Qwen/ }))
    expect(scr().hasAttribute('data-list')).toBe(false)
  })

  it('keeps the details beside a wide page as they were left, and over a smaller one only when asked for', async () => {
    const { unmount } = show(<Models />)
    expect(scr().dataset.details).toBe('beside')
    await press(screen.getByRole('button', { name: 'Details' }))
    expect(scr().dataset.details).toBeUndefined()
    unmount()
    show(<Models />).unmount()
    expect(useSettings.getState().own['ui.inspector.models']).toBe(false)
    width = 900
    show(<Models />)
    expect(scr().dataset.details).toBeUndefined()
    await press(screen.getByRole('button', { name: 'Details' }))
    expect(scr().dataset.details).toBe('over')
    fireEvent.keyDown(screen.getByText('32,768 tokens'), { key: 'Escape' })
    expect(scr().dataset.details).toBeUndefined()
  })

  it('has no button for details where there are none', () => {
    show(<Models details={false} />)
    expect(screen.queryByRole('button', { name: 'Details' })).toBeNull()
  })

  it('has columns whose width the keyboard changes too, kept for this screen', () => {
    show(<Models />)
    const edge = screen.getAllByRole('separator', { name: 'Width of this column' })[0]!
    expect(edge.getAttribute('aria-valuenow')).toBe('17')
    fireEvent.keyDown(edge, { key: 'ArrowRight' })
    expect(useSettings.getState().own['ui.width.models.side']).toBe(17.5)
    expect(scr().style.getPropertyValue('--scr-side')).toBe('17.5rem')
    fireEvent.keyDown(edge, { key: 'End' })
    expect(scr().style.getPropertyValue('--scr-side')).toBe('26rem')
    fireEvent.keyDown(edge, { key: 'ArrowRight' })
    expect(scr().style.getPropertyValue('--scr-side')).toBe('26rem')
    fireEvent.doubleClick(edge)
    expect(useSettings.getState().own['ui.width.models.side']).toBeUndefined()
  })

  it('is gone through with F6, a column at a time', () => {
    show(<Models />)
    const first = screen.getByRole('button', { name: /On this computer/ })
    act(() => first.focus())
    fireEvent.keyDown(first, { key: 'F6' })
    expect(document.activeElement?.closest('.scr__main')).toBeTruthy()
    fireEvent.keyDown(document.activeElement!, { key: 'F6', shiftKey: true })
    expect(document.activeElement?.closest('.scr__side')).toBeTruthy()
  })

  it('has its list\'s own head between its places and what is open', () => {
    show(<Screen name="mail"><Side rail icon={Box} title="Email"><List><Place icon={HardDrive} name="Inbox" /></List></Side><Mid label="Mail" title="Inbox"><List><Row title="Anna" /></List></Mid><Main title="Hello"><p>Text</p></Main></Screen>)
    expect(within(screen.getByRole('region', { name: 'Mail' })).getByRole('heading', { name: 'Inbox' })).toBeTruthy()
  })
})

describe('a list', () => {
  it('is gone through with the arrows, Home, End and the first letter', () => {
    show(<Models />)
    const at = () => (document.activeElement as HTMLElement).dataset.item
    act(() => screen.getByRole('button', { name: /^Qwen/ }).focus())
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' })
    expect(at()).toBe('Gemma')
    fireEvent.keyDown(document.activeElement!, { key: 'g' })
    expect(at()).toBe('Granite')
    fireEvent.keyDown(document.activeElement!, { key: 'g' })
    expect(at()).toBe('Gemma')
    fireEvent.keyDown(document.activeElement!, { key: 'Home' })
    expect(at()).toBe('On this computer')
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowUp' })
    expect(document.activeElement).toBe(screen.getByRole('searchbox', { name: 'Search models' }))
  })

  it('offers what can be done with a thing behind its button and behind a right click', async () => {
    renamed.mockClear()
    show(<Models />)
    await press(screen.getByRole('button', { name: 'More for Gemma' }))
    await press(await screen.findByRole('menuitem', { name: 'Rename…' }))
    fireEvent.contextMenu(screen.getByRole('button', { name: /^Granite/ }))
    await press(await screen.findByRole('menuitem', { name: 'Rename…' }))
    expect(renamed.mock.calls).toEqual([['Gemma'], ['Granite']])
  })

  it('keeps a group shut', async () => {
    const { unmount } = show(<Models />)
    await press(screen.getByRole('button', { name: 'Here' }))
    expect(screen.queryByRole('button', { name: /^Gemma/ })).toBeNull()
    unmount()
    show(<Models />)
    expect(screen.getByRole('button', { name: 'Here' }).getAttribute('aria-expanded')).toBe('false')
  })
})

describe('the search box', () => {
  it('is reached with Ctrl+F, emptied with Escape, and left with the arrow down', async () => {
    show(<Models />)
    const box = screen.getByRole('searchbox', { name: 'Search models' }) as HTMLInputElement
    act(() => screen.getByRole('button', { name: 'New session' }).focus())
    fireEvent.keyDown(document.activeElement!, { key: 'f', ctrlKey: true })
    expect(document.activeElement).toBe(box)
    fireEvent.change(box, { target: { value: 'gem' } })
    expect(screen.queryByRole('button', { name: /^Granite/ })).toBeNull()
    fireEvent.keyDown(box, { key: 'Escape' })
    expect(box.value).toBe('')
    fireEvent.keyDown(box, { key: 'ArrowDown' })
    expect((document.activeElement as HTMLElement).dataset.item).toBe('On this computer')
  })

  it('comes back with its list in a narrow window', () => {
    width = 500
    show(<Models />)
    fireEvent.keyDown(document.body, { key: 'f', ctrlKey: true })
    expect(scr().hasAttribute('data-list')).toBe(true)
    expect(document.activeElement).toBe(screen.getByRole('searchbox', { name: 'Search models' }))
  })

  it('has its filters behind one button that says how many are on, and stays open to choose several', async () => {
    show(<Models />)
    await press(screen.getByRole('button', { name: 'Filters' }))
    await press(await screen.findByRole('menuitemcheckbox', { name: 'See pictures' }))
    expect(screen.getByRole('menuitemcheckbox', { name: 'See pictures' }).getAttribute('aria-checked')).toBe('true')
    await press(screen.getByRole('menuitem', { name: 'Show everything' }))
    expect(await screen.findByRole('button', { name: 'Filters' })).toBeTruthy()
  })
})

describe('the details of a screen', () => {
  const beside = createRef<Beside>(), came = vi.fn()
  function Chat(more: Partial<React.ComponentProps<typeof Screen>>) {
    return <Screen name="chat" details={<p>About them</p>} detailsRef={beside} onDetails={came} {...more}><Main title="Anna" actions={<Own />}><p>Hello</p></Main></Screen>
  }
  const Own = () => { const { details } = useScreen(); return <button type="button" onClick={details?.toggle}>Ask</button> }
  const shown = () => screen.queryByRole('complementary', { name: 'Details' })
  beforeEach(() => came.mockClear())

  it('may begin shut, and are kept as the person leaves them', async () => {
    const { unmount } = show(<Chat detailsShut />)
    expect(shown()).toBeNull()
    await press(screen.getByRole('button', { name: 'Details' }))
    expect(shown()).toBeTruthy()
    unmount(); show(<Chat detailsShut />)
    expect(shown()).toBeTruthy()
  })
  it('are shown and shut by what is around the screen, which is told', () => {
    show(<Chat detailsShut />)
    act(() => beside.current!.show(true))
    expect([Boolean(shown()), beside.current!.open, beside.current!.over]).toEqual([true, true, false])
    act(() => beside.current!.show(false))
    expect(shown()).toBeNull()
    expect(came.mock.calls).toEqual([[true], [false]])
  })
  it('have no button in the head where the screen has its own', async () => {
    show(<Chat detailsShut detailsBy="screen" />)
    expect(screen.queryByRole('button', { name: 'Details' })).toBeNull()
    await press(screen.getByRole('button', { name: 'Ask' }))
    expect(shown()).toBeTruthy()
  })
  it('give the keyboard back to what opened them, where they stand over the page', async () => {
    width = 800
    show(<Chat />)
    expect(shown()).toBeNull()
    screen.getByText('Ask').focus()
    await press(screen.getByText('Ask'))
    screen.getByRole('button', { name: 'Hide details' }).focus()
    await press(screen.getByRole('button', { name: 'Hide details' }))
    expect(shown()).toBeNull()
    expect(document.activeElement).toBe(screen.getByText('Ask'))
  })
  it('have the only heading over a small conversation in them; beside them it has its own', async () => {
    const ask = <AskBeside about={{ kind: 'chat', named: 'telegram:1', title: 'Anna' }} title="About Anna" suggestions={[]} onClose={() => {}} />
    const { unmount } = show(<Chat details={ask} detailsTitle="Ask" />)
    expect(screen.getByRole('region', { name: 'About Anna' })).toBeTruthy()
    expect(screen.queryByText('About Anna')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Close' })).toBeNull()
    unmount(); show(ask)
    expect(screen.getByText('About Anna')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Close' })).toBeTruthy()
  })
})

describe('a row', () => {
  it('gives its press on, and a narrow window stays at the list where the press opened nothing', () => {
    width = 500
    const seen: boolean[] = []
    show(<Screen name="r" start="list"><Side icon={Box} title="R"><List label="R"><Row title="One" onSelect={(e) => { seen.push(e.ctrlKey); if (e.ctrlKey) e.preventDefault() }} /></List></Side><Main title="One"><p>It</p></Main></Screen>)
    const one = screen.getByRole('button', { name: 'One' })
    fireEvent.click(one, { ctrlKey: true })
    expect(scr().hasAttribute('data-list')).toBe(true)
    fireEvent.click(one)
    expect(scr().hasAttribute('data-list')).toBe(false)
    expect(seen).toEqual([true, false])
  })
  it('is chosen with others by Ctrl, Shift, Space and its box, and opened by a plain press', () => {
    const open = vi.fn(), choose = vi.fn(), middle = vi.fn()
    show(<List label="R"><Row title="One" sub="First" onSelect={open} onChoose={choose} chosen onAuxClick={middle} /><Row title="Two" onSelect={open} /></List>)
    const one = screen.getByRole('button', { name: /^One/ }), box = screen.getByRole<HTMLInputElement>('checkbox', { name: 'Choose One, First' })
    fireEvent.click(one, { ctrlKey: true }); fireEvent.click(one, { shiftKey: true }); fireEvent.keyDown(one, { key: ' ' }); fireEvent.click(box, { shiftKey: true })
    expect(choose.mock.calls).toEqual([[false], [true], [false], [true]])
    expect([box.checked, one.closest('.d-item')?.hasAttribute('data-chosen')]).toEqual([true, true])
    expect(open).not.toHaveBeenCalled()
    fireEvent.click(one)
    expect(open).toHaveBeenCalledTimes(1)
    fireEvent(one, new MouseEvent('auxclick', { button: 1, bubbles: true }))
    expect(middle).toHaveBeenCalledTimes(1)
    expect(screen.getAllByRole('checkbox')).toHaveLength(1)
  })
})

describe('a face', () => {
  it('is letters where there is no picture, and always of one colour', () => {
    const { container } = render(<><Face name="Anna Keller" /><Face name="Anna Keller" /><Face name="山田 太郎" /><Face name="🌵" /><Face name="ß" /></>)
    const all = [...container.querySelectorAll<HTMLElement>('.d-face')]
    expect(all.map((f) => f.textContent)).toEqual(['AK', 'AK', '山太', '', 'SS'])
    expect(all[0]!.style.getPropertyValue('--_hue')).toBe(all[1]!.style.getPropertyValue('--_hue'))
  })
  it('falls back to letters when its picture does not come', () => {
    const { container } = render(<Face name="Anna Keller" picture="/gone.png" />)
    fireEvent.error(container.querySelector('img')!)
    expect(container.textContent).toBe('AK')
  })
  it('says how many are not read', () => {
    render(<><Unread n={0} /><Unread n={12} /><Unread n={4000} /></>)
    expect(screen.getAllByLabelText(/not read/).map((u) => u.textContent)).toEqual(['12', '999+'])
  })
})
