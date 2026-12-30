/* The Markets screen: finding a symbol, the watchlist, alerts, drawings, layouts, and a strategy's test. */
import { beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { setting } from '@/data/settings'
import { useToasts } from '@/data/toasts'
import { Markets } from '@/features/markets'
import { matching } from '@/features/markets/find'
import { side, tradesCsv } from '@/features/markets/tester'
import type { Trade } from '@/features/markets/pine-run'
import { percent, wayOf } from '@/features/markets/kept'
import { holdView, pricesOf, rangeOf, roundTicks, timeTicks } from '@/features/markets/scale'
import { moved } from '@/features/markets/shapes'
import { FakeCore, LATER, Refusal, settle } from './fake-core'

const DAY = 86_400_000
const NAMES: Record<string, string> = { 'BTC/EUR': 'Bitcoin in euros', 'ETH/EUR': 'Ether in euros', 'EUR/USD': 'Euro in dollars' }
const symbols = Object.entries(NAMES).map(([id, name]) => ({ id, name, kind: id === 'EUR/USD' ? 'currency' : 'crypto', from: 'Kraken', intervals: [60, 1440] }))
const candles = (p: string) => ({ symbol: decodeURIComponent(/symbol=([^&]+)/.exec(p)![1]!), interval: 1440, from: 'Kraken', age_ms: 0, candles: Array.from({ length: 40 }, (_, i) => ({ t: i * DAY, o: 100, h: 110, l: 90, c: 100 + (i % 3), v: 1 })) })
const alert = (more = {}) => ({ id: 'a1', symbol: 'ETH/EUR', kind: 'price', about: {}, price: 120, direction: 'cross', every_time: false, message: '', state: 'on', ends_at: null, note: null, last_price: null, last_value: null, created_at: 1, checked_at: null, fired: 0, fired_at: null, ...more })
const line = { id: 1, type: 'hline', a: { t: 3 * DAY, p: 100 }, b: { t: 3 * DAY, p: 100 } }
const trade = (n: number, profit: number, more: Partial<Trade> = {}): Trade => ({ n, long: true, entry: { bar: 1, time: DAY, price: 100, signal: 'Long' }, exit: { bar: 2, time: 2 * DAY, price: 100 + profit, signal: 'Out, now' }, qty: 1, profit, profit_pct: profit, runup: 1, drawdown: -1, cumulative: profit, bars: 1, ...more })

let core: FakeCore
const show = async (at = '/markets') => { const r = render(<MemoryRouter initialEntries={[at]}><Markets /></MemoryRouter>); await settle(5); return r }
const press = async (name: string | RegExp) => { fireEvent.click(screen.getAllByRole('button', { name })[0]!); await settle(5) }
const choose = async (menu: string | RegExp, entry: string | RegExp) => {
  await press(menu)
  fireEvent.click(await screen.findByRole('menuitem', { name: entry })); await settle(10)
}
/** An entry that is ticked or says more than its name. */
const pick = async (menu: RegExp, entry: string) => {
  await press(menu)
  fireEvent.click([...document.querySelectorAll('[role^="menuitem"]')].find((i) => i.textContent!.startsWith(entry))!); await settle(10)
}
const open = () => document.querySelector('.mkr__name')?.textContent
const rows = () => [...document.querySelectorAll('.mkr__row')].map((e) => e.textContent)
const said = () => useToasts.getState().toasts.map((t) => t.text).join(' | ')
const finder = () => screen.getByRole('combobox', { name: /symbol/i })

beforeEach(() => {
  core = new FakeCore()
  localStorage.clear()
  localStorage.setItem('demido.markets.symbol', 'BTC/EUR')
  useToasts.setState({ toasts: [] })
  core.reply('GET', /^\/(local-)?models|^\/providers/, () => [])
  core.reply('GET', /^\/settings/, () => ({}))
  core.reply('GET', /^\/markets\/(built-in|history|alerts|layouts|scripts)$/, () => [])
  core.reply('GET', /^\/markets\/symbols$/, () => symbols)
  core.reply('GET', /^\/markets\/stocks$/, () => ({ key: null, asked_this_hour: 0, per_hour: 50 }))
  core.reply('GET', /^\/markets\/candles/, (_, p) => candles(p))
})

describe('finding a symbol', () => {
  it('is typing, the arrows and Enter; Escape empties it first', async () => {
    await show()
    const box = finder()
    fireEvent.focus(box); fireEvent.change(box, { target: { value: 'eur' } }); await settle(5)
    expect(screen.getAllByRole('option')[0]!.textContent).toContain('EUR/USD')
    fireEvent.keyDown(box, { key: 'Escape' }); await settle(5)
    expect((box as HTMLInputElement).value).toBe('')
    fireEvent.change(box, { target: { value: 'eth' } }); await settle(5)
    fireEvent.keyDown(box, { key: 'Enter' }); await settle(5)
    expect(open()).toContain('ETH/EUR')
    expect(localStorage.getItem('demido.markets.symbol')).toBe('ETH/EUR')
  })
  it('puts what begins with the word first, and knows a pair without its stroke', () => {
    const all = symbols as Parameters<typeof matching>[0]
    expect(matching(all, 'eur').map((s) => s.id)).toEqual(['EUR/USD', 'BTC/EUR', 'ETH/EUR'])
    expect(matching(all, 'btceur').map((s) => s.id)).toEqual(['BTC/EUR'])
    expect(matching(all, '  ')).toHaveLength(3)
  })
  it('opens the one the address names', async () => {
    await show('/markets?symbol=EUR/USD')
    expect(open()).toContain('EUR/USD')
  })
})

describe('the watchlist', () => {
  it('is moved about by its menu, and what is moved is kept', async () => {
    await show()
    const before = rows()
    await choose(`More for ${before[0]}`, 'Move down')
    expect(rows().slice(0, 2)).toEqual([before[1], before[0]])
    expect((setting('markets.watch', []) as string[]).slice(0, 2)).toEqual([before[1], before[0]])
  })
})

describe('an alert', () => {
  it('takes a price with a comma, and none that is no price', async () => {
    core.reply('POST', /^\/markets\/alerts$/, (b) => ({ ...alert(), ...(b as object) }))
    await show()
    await press(/^(New|Add an) alert/)
    const dialog = within(screen.getByRole('dialog')), price = dialog.getByLabelText('Price')
    fireEvent.change(price, { target: { value: 'soon' } })
    expect((dialog.getByRole('button', { name: 'Set the alert' }) as HTMLButtonElement).disabled).toBe(true)
    fireEvent.change(price, { target: { value: '99,5' } })
    fireEvent.click(dialog.getByRole('button', { name: 'Set the alert' })); await settle(10)
    expect(core.last('POST', /alerts$/).body).toEqual({ symbol: 'BTC/EUR', kind: 'price', about: {}, price: 99.5, direction: 'cross', every_time: false, message: '', ends_at: null })
    expect(screen.queryByRole('dialog')).toBeNull()
  })
  it('stays open with what was typed when the core refuses it', async () => {
    core.reply('POST', /^\/markets\/alerts$/, () => new Refusal(422, 'invalid', 'There are already 200 alerts.'))
    await show()
    await press(/^(New|Add an) alert/)
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Set the alert' })); await settle(10)
    expect(screen.getByRole('dialog').textContent).toContain('There are already 200 alerts.')
  })
  it('that was removed can be set again as it was', async () => {
    core.reply('GET', /^\/markets\/alerts$/, () => [alert({ message: 'Look', every_time: true })])
    core.reply('DELETE', /alerts\/a1$/, () => ({}))
    core.reply('POST', /^\/markets\/alerts$/, (b) => b)
    await show()
    await choose('More for the alert on ETH/EUR', 'Remove')
    const undo = useToasts.getState().toasts.find((t) => t.action?.label === 'Set it again')
    undo!.action!.run(); await settle(5)
    expect(core.last('POST', /alerts$/).body).toEqual({ symbol: 'ETH/EUR', kind: 'price', about: {}, price: 120, direction: 'cross', every_time: true, message: 'Look', ends_at: null })
  })
})

describe('drawings', () => {
  const drawn = () => (JSON.parse(localStorage.getItem('demido.markets.drawn') ?? '{}') as Record<string, unknown[]>)['BTC/EUR'] ?? []
  it('that were removed come back with Undo, and go again with Redo', async () => {
    localStorage.setItem('demido.markets.drawn', JSON.stringify({ 'BTC/EUR': [line], 'ETH/EUR': [line] }))
    await show()
    await press('Remove every drawing')
    expect(drawn()).toHaveLength(0)
    await press('Undo')
    expect(drawn()).toEqual([line])
    await press('Redo')
    expect(drawn()).toHaveLength(0)
    expect(JSON.parse(localStorage.getItem('demido.markets.drawn')!)['ETH/EUR']).toHaveLength(1)
  })
  it('have one place among what Tab goes through, and the arrows go from tool to tool', async () => {
    await show()
    const tools = within(screen.getByRole('toolbar', { name: 'Drawing tools' })), first = tools.getByRole('button', { name: 'Move and zoom' })
    expect(tools.getAllByRole('button').filter((b) => b.tabIndex === 0)).toEqual([first])
    first.focus(); fireEvent.keyDown(first, { key: 'ArrowDown' })
    expect(document.activeElement).toBe(tools.getByRole('button', { name: 'Trend line' }))
  })
  it('are moved by one end, or whole', () => {
    const d = { id: 1, type: 'trend' as const, a: { i: 1, p: 10 }, b: { i: 5, p: 20 } }
    expect(moved(d, 'a', { i: 1, p: 1 })).toMatchObject({ a: { i: 2, p: 11 }, b: { i: 5, p: 20 } })
    expect(moved(d, 'all', { i: 1, p: 1 })).toMatchObject({ a: { i: 2, p: 11 }, b: { i: 6, p: 21 } })
    expect(moved({ ...d, type: 'hline' }, 'a', { i: 0, p: 3 })).toMatchObject({ a: { p: 13 }, b: { p: 23 } })
  })
})

describe('a layout', () => {
  it('is not saved under a name another one has, and says so before asking', async () => {
    core.reply('GET', /^\/markets\/layouts$/, () => [{ id: 'l1', name: 'Morning', layout: {}, updated_at: 1 }])
    await show()
    await choose('Layouts', /^Save this chart/)
    const dialog = within(screen.getByRole('dialog')), name = dialog.getByLabelText(/^Name/), save = () => dialog.getByRole('button', { name: 'Save' }) as HTMLButtonElement
    fireEvent.change(name, { target: { value: ' Morning ' } })
    expect(dialog.getByText('Another layout has this name.')).toBeTruthy()
    expect(save().disabled).toBe(true)
    fireEvent.change(name, { target: { value: 'Evening' } })
    expect(save().disabled).toBe(false)
  })
  it('that is saved slowly does not take the place of the one opened meanwhile', async () => {
    const two = [{ id: 'l1', name: 'Morning', layout: { symbol: 'BTC/EUR' }, updated_at: 1 }, { id: 'l2', name: 'Evening', layout: { symbol: 'ETH/EUR' }, updated_at: 1 }]
    localStorage.setItem('demido.markets.layout', '"l1"')
    core.reply('GET', /^\/markets\/layouts$/, () => two)
    core.reply('PUT', /^\/markets\/layouts$/, () => LATER)
    await show()
    await pick(/^Layout/, 'Save now')
    const saving = core.last('PUT', /^\/markets\/layouts$/)
    expect(saving.body).toMatchObject({ id: 'l1' })
    await pick(/^Layout/, 'Evening')
    expect(open()).toContain('ETH/EUR')
    await saving.answer(two[0])
    expect(localStorage.getItem('demido.markets.layout')).toBe('"l2"')
  })
})

describe('a script', () => {
  const script = (n: number) => ({ id: `s${n}`, name: `Script ${n}`, source: `indicator("Script ${n}")\nplot(close * ${n})`, updated_at: 1 })
  const kept = () => core.last('PUT', /^\/markets\/scripts$/).body
  beforeEach(async () => {
    // The editor measures its text, which jsdom does not.
    Range.prototype.getClientRects = () => [] as unknown as DOMRectList
    core.reply('GET', /^\/markets\/scripts$/, () => [script(1), script(2)])
    core.reply('PUT', /^\/markets\/scripts$/, (b) => ({ ...(b as object), id: (b as { id: string | null }).id ?? 'new', updated_at: 2 }))
    core.reply('POST', /^\/markets\/pine\/run$/, () => ({ ran: null, error: null, times: [] }))
    await show()
    await press('Pine editor')
    await pick(/^Script: /, 'Script 1')
  })
  it('that is brought back is kept as itself, not over the one that was opened after it', async () => {
    await pick(/^Script: /, 'Script 2')
    const back = useToasts.getState().toasts.at(-1)!
    expect(back.action?.label).toBe('Back to what was there')
    act(() => back.action!.run())
    await press('Keep')
    expect(kept()).toEqual({ id: 's1', name: 'Script 1', source: script(1).source })
  })
  it('is kept as a copy beside itself', async () => {
    await pick(/^Script: /, 'Keep as a copy')
    expect(kept()).toEqual({ id: null, name: 'Script 1', source: script(1).source })
  })
  it('gives way to the example, which is not kept in its place', async () => {
    await press('Strategy tester')
    await press('Try an example strategy')
    await press('Keep')
    expect(kept()).toMatchObject({ id: null })
  })
})

describe("a strategy's test", () => {
  const trades = [trade(1, 10), trade(2, -4), trade(3, 2, { exit: null })]
  it('counts closed trades only, and a side without losses has no factor', () => {
    expect(side(trades)).toMatchObject({ trades: 2, wins: 1, losses: 1, open: 1, net: 6, factor: 2.5, profitable: 50, largestLoss: -4 })
    expect(side([trade(1, 10)]).factor).toBeNull()
    expect(side([])).toMatchObject({ trades: 0, profitable: null, avg: null, largestWin: null })
  })
  it('is written as a table with a row for each order, and commas kept whole', () => {
    const lines = tradesCsv(trades, 'EUR').trim().split('\n')
    expect(lines).toHaveLength(1 + 2 + 2 + 1)
    expect(lines[1]).toBe('1,Exit long,"Out, now",1970-01-03T00:00:00.000Z,110,1,10,10,10,1,-1')
    expect(lines[5]).toBe('3,Entry long,Long,1970-01-02T00:00:00.000Z,100,1,2,2,,,')
  })
  it('says what to do while no strategy is on the chart', async () => {
    await show()
    await press('Strategy tester')
    expect(screen.getByRole('button', { name: 'Try an example strategy' })).toBeTruthy()
  })
})

describe('the axes', () => {
  it('have round prices, whichever the size of them', () => {
    expect(roundTicks(0.98, 1.13, 4)).toEqual([1, 1.05, 1.1])
    expect(roundTicks(68_100, 90_200, 5)).toEqual([70_000, 75_000, 80_000, 85_000, 90_000])
    expect(roundTicks(5, 5, 5)).toEqual([])
  })
  it('give a price for a height that is at that height, evenly and logarithmically', () => {
    for (const log of [false, true]) {
      const { Y, P, ticks } = pricesOf({ lo: 10, hi: 1000, high: 400, log })
      for (const v of [10, 55, 999]) expect(P(Y(v))).toBeCloseTo(v, 6)
      expect(ticks.length).toBeGreaterThan(2)
      for (const t of ticks) { expect(Y(t)).toBeGreaterThanOrEqual(0); expect(Y(t)).toBeLessThanOrEqual(400) }
    }
    expect(pricesOf({ lo: -5, hi: 5, high: 400, log: true }).log).toBe(false)
  })
  it('hold what is shown, also where nothing moves or nothing is', () => {
    const flat = Array.from({ length: 5 }, (_, i) => ({ t: i, o: 7, h: 7, l: 7, c: 7, v: 0 }))
    for (const log of [false, true]) { const r = rangeOf(flat, 0, 5, [], log); expect(r.lo).toBeLessThan(7); expect(r.hi).toBeGreaterThan(7) }
    expect(rangeOf([], 0, 0, [], false)).toEqual({ lo: 0, hi: 1 })
    expect(rangeOf(flat, 0, 5, [[null, 20, null, null, null]], false).hi).toBeGreaterThan(20)
  })
  it('keep an indicator in sight, but never at the cost of the candles', () => {
    const row = [10, 12, 11].map((c, i) => ({ t: i, o: c, h: c, l: c, c, v: 0 })), without = rangeOf(row, 0, 3, [], false)
    expect(rangeOf(row, 0, 3, [], false, [[12.5, null, 12.5]]).hi).toBeGreaterThan(12.5)
    const far = rangeOf(row, 0, 3, [], false, [[500, null, -500]])
    expect(far.hi - far.lo).toBeLessThan(2.1 * (without.hi - without.lo))
  })
  it('write no two times over one another, and a month before a day', () => {
    const times = Array.from({ length: 90 }, (_, i) => new Date(2026, 0, 1 + i).getTime()), ticks = timeTicks(times, 0, 90, 8)
    const at = ticks.map((t) => t.i).sort((a, b) => a - b)
    at.slice(1).forEach((i, k) => expect((i - at[k]!) * 8).toBeGreaterThanOrEqual(58))
    expect(ticks.filter((t) => t.strong).map((t) => t.text)).toEqual(['Feb', 'Mar'])
  })
  it('never lose the candles: there are always some in view', () => {
    expect(holdView(-500, 100, 400).end).toBeGreaterThan(0)
    expect(holdView(9_999, 100, 400)).toEqual({ count: 100, end: 440 })
    expect(holdView(3, 100, 3).count).toBeLessThanOrEqual(16)
  })
})

describe('how far a price moved', () => {
  it('has a sign, but not where it rounds to nothing', () => {
    expect([1.2, -1.2, 0, 0.001, -0.004, -0.006, null, NaN].map((v) => percent(v))).toEqual(['+1.20%', '−1.20%', '0.00%', '0.00%', '0.00%', '−0.01%', '–', '–'])
    expect([1.2, 0.001, -0.004, -0.006].map(wayOf)).toEqual(['up', undefined, undefined, 'down'])
  })
})
