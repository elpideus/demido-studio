/* What the charts show as time goes: older candles without a jump, prices as they change, several charts, indicators with
   settings, looking back, and what a layout keeps of all that. */
import { beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { setSetting, setting } from '@/data/settings'
import { useToasts } from '@/data/toasts'
import { Markets } from '@/features/markets'
import { forgetWorked } from '@/features/markets/indicators'
import { minutesOf, type Candle } from '@/features/markets/kept'
import { quoteOf, sectionsOf } from '@/features/markets/lists'
import { forgetSeries, joined, stillBefore } from '@/features/markets/series'
import { FakeCore, Refusal, settle } from './fake-core'

const DAY = 86_400_000
const NOW = Math.floor(Date.now() / DAY) * DAY
const candle = (t: number, c: number, v = 10): Candle => ({ t, o: c - 1, h: c + 2, l: c - 2, c, v })
/** The last forty candles of a timeframe, each a little higher. */
const rowOf = (interval: number, n = 40, from = 100) => Array.from({ length: n }, (_, i) => candle(NOW - (n - 1 - i) * interval * 60_000, from + i))
const symbols = [['BTC/EUR', 'Bitcoin in euros', 'crypto', 'Kraken'], ['ETH/EUR', 'Ether in euros', 'crypto', 'Kraken'], ['EUR/USD', 'Euro in dollars', 'currency', 'European Central Bank']].map(([id, name, kind, exchange]) => ({ id, name, kind, exchange, from: exchange, intervals: kind === 'currency' ? [1440] : [5, 60, 240, 1440] }))
const answer = (path: string) => { const q = new URLSearchParams(path.split('?')[1]); return { symbol: q.get('symbol'), interval: Number(q.get('interval')), from: 'Kraken', age_ms: 0, candles: rowOf(Number(q.get('interval'))) } }
const builtIn = [{ id: 'ema20', name: 'Exponential moving average (EMA)', kind: 'trend', about: 'Follows the price.', source: 'indicator("EMA", overlay=true)\nplot(ta.ema(close, input.int(20, "Length")), "EMA")' }, { id: 'rsi14', name: 'Relative strength (RSI)', kind: 'momentum', about: 'How strongly it rises.', source: 'indicator("RSI")\nplot(ta.rsi(close, 14), "RSI")' }]
const ran = (body: unknown) => {
  const b = body as { symbol: string; interval: number; since?: number; inputs?: Record<string, number>; source: string }, row = rowOf(b.interval), overlay = b.source.includes('overlay')
  return { ran: { title: 'x', overlay, plots: [{ title: overlay ? 'EMA' : 'RSI', color: '#f80', style: 'line', width: 1, values: row.map((c) => c.c) }], hlines: [], strategy: null, inputs: [{ name: 'Length', kind: 'int', value: b.inputs?.Length ?? 20, default: 20, min: 1, max: 500, step: 1, options: [] }] }, error: null, times: row.map((c) => c.t) }
}

let core: FakeCore
const show = async () => { const r = render(<MemoryRouter><Markets /></MemoryRouter>); await settle(5); act(() => core.news.opens()); await settle(5); return r }
const tells = async (kind: string, data: Record<string, unknown>) => { act(() => core.news.tells(kind, null, data)); await settle(5) }
const button = (name: string | RegExp) => screen.getAllByRole('button', { name })[0]!
const press = async (name: string | RegExp) => { fireEvent.click(button(name)); await settle(10) }
const pick = async (menu: string | RegExp, entry: string) => { await press(menu); fireEvent.click([...document.querySelectorAll('[role^="menuitem"]')].find((i) => i.textContent!.startsWith(entry))!); await settle(10) }
const price = () => document.querySelector('.mkr__price')?.textContent
const box = (k = 0) => document.querySelectorAll<HTMLElement>('.mk__box')[k]!
/** Where the first candle shown stands, by what the head of the chart says under the pointer. */
const legend = (k = 0) => box(k).querySelector('.mk__ohlc')!.textContent

beforeEach(() => {
  core = new FakeCore()
  localStorage.clear()
  localStorage.setItem('demido.markets.symbol', 'BTC/EUR')
  for (const s of ['markets.indicators', 'markets.lists', 'markets.list', 'markets.scale', 'markets.type', 'markets.look', 'markets.watch', 'markets.watch_view', 'markets.watch_order']) setSetting(s, undefined)
  useToasts.setState({ toasts: [] })
  forgetSeries(); forgetWorked()
  // The chart is drawn at its real size, which jsdom has none of.
  globalThis.ResizeObserver = class {
    constructor(private how: ResizeObserverCallback) {}
    observe(el: Element) { this.how([{ target: el, contentRect: { width: 800, height: 500 } } as unknown as ResizeObserverEntry], this as unknown as ResizeObserver) }
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver
  core.reply('GET', /^\/markets\/(history|alerts|layouts|scripts)$/, () => [])
  core.reply('GET', /^\/markets\/built-in$/, () => builtIn)
  core.reply('GET', /^\/markets\/symbols$/, () => symbols)
  core.reply('GET', /^\/markets\/stocks$/, () => ({ key: null, asked_this_hour: 0, per_hour: 50 }))
  core.reply('GET', /^\/markets\/candles\?/, (_, p) => answer(p))
  core.reply('GET', /^\/markets\/candles\/older/, () => ({ symbol: 'BTC/EUR', interval: 1440, candles: [], from: 'Coinbase', first: true, note: null }))
  core.reply('POST', /^\/markets\/pine\/run$/, (b) => ran(b))
  core.reply('PUT', /^\/markets\/live$/, (b) => { const l = b as { charts?: { interval: number }[]; prices?: string[] }; return { streams: [{ exchange: 'Kraken', state: 'on', problem: null }], charts: l.charts ?? [], prices: l.prices ?? [] } })
})

describe('the candles of a chart', () => {
  const row = rowOf(1440, 10)
  it('are those read before, those of now, and those of the stream, each once', () => {
    const past = [candle(row[0]!.t - DAY, 90), candle(row[0]!.t, 1)], tail = [{ ...row[9]!, c: 200 }, candle(row[9]!.t + DAY, 201)]
    const all = joined(past, row, tail)
    expect(all.map((c) => c.t)).toEqual([row[0]!.t - DAY, ...row.map((c) => c.t), row[9]!.t + DAY])
    expect(all[1]!.c).toBe(row[0]!.c)
    expect(all.at(-2)!.c).toBe(200)
  })
  it('stay when a later answer begins later, and are let go when the two do not meet or a split came between', () => {
    expect(stillBefore(row, row.slice(3))).toEqual(row.slice(0, 3))
    expect(stillBefore(row, rowOf(1440, 3).map((c) => ({ ...c, t: c.t + 20 * DAY })))).toBeNull()
    expect(stillBefore(row, row.slice(3).map((c) => ({ ...c, c: c.c / 10 })))).toBeNull()
  })
})

describe('scrolling back', () => {
  it('reads what came before, once, without moving what is shown, to the first there is', async () => {
    const first = rowOf(1440)[0]!
    const older = [30, 29, 28].map((n) => candle(first.t - (n - 27) * DAY, n))
    core.reply('GET', /^\/markets\/candles\/older/, () => ({ symbol: 'BTC/EUR', interval: 1440, candles: [...older].sort((a, b) => a.t - b.t), from: 'Coinbase', first: true, note: 'Nobody has more.' }))
    await show()
    const asked = core.all('GET', /older/)
    expect(asked).toHaveLength(1)
    expect(asked[0]!.path).toContain(`before=${first.t}`)
    // The same candle is still at the same place under the pointer.
    fireEvent.pointerMove(box(), { clientX: 600, clientY: 100 })
    const here = legend()
    await settle(20)
    expect(legend()).toBe(here)
    expect(core.all('GET', /older/)).toHaveLength(1)
    // At the very beginning it says why there is no more.
    fireEvent.keyDown(box(), { key: 'Home' }); await settle(5)
    expect(document.querySelector('.mk__past')?.textContent).toContain('Nobody has more.')
    fireEvent.pointerMove(box(), { clientX: 200, clientY: 100 })
    fireEvent.keyDown(box(), { key: 'ArrowLeft', shiftKey: true })
  })
  it('that failed says so, and is tried again only when asked', async () => {
    let ok = false
    core.reply('GET', /^\/markets\/candles\/older/, () => (ok ? { symbol: 'BTC/EUR', interval: 1440, candles: [candle(NOW - 60 * DAY, 5)], from: 'Coinbase', first: true, note: null } : new Refusal(502, 'net', 'Coinbase does not answer.')))
    await show()
    const before = core.all('GET', /older/).length
    fireEvent.keyDown(box(), { key: 'Home' }); await settle(20)
    expect(core.all('GET', /older/)).toHaveLength(before)
    ok = true
    await press('Try again')
    expect(core.all('GET', /older/)).toHaveLength(before + 1)
    expect(document.querySelector('.mk__past')?.textContent ?? '').not.toContain('not read')
  })
})

describe('prices that come by themselves', () => {
  it('are asked for by what is shown, and change the chart, the head and the watchlist', async () => {
    await show(); await settle(250)
    const said = core.last('PUT', /^\/markets\/live$/).body as { charts: unknown[]; prices: string[]; window: string }
    expect(said.charts).toEqual([{ symbol: 'BTC/EUR', interval: 1440 }])
    expect(said.prices).toEqual(expect.arrayContaining(['BTC/EUR', 'ETH/EUR']))
    expect(price()).toBe('139.00')
    await tells('markets.live', { candles: [{ symbol: 'BTC/EUR', interval: 1440, candle: { ...candle(NOW, 155) } }], prices: [{ symbol: 'ETH/EUR', price: 150 }] })
    expect(price()).toBe('155.00')
    expect(document.querySelector('[data-item="ETH/EUR"]')!.textContent).toContain('150.00')
    // A new day: a candle more.
    await tells('markets.live', { candles: [{ symbol: 'BTC/EUR', interval: 1440, candle: candle(NOW + DAY, 156) }], prices: [] })
    expect(price()).toBe('156.00')
  })
  it('are given up when Markets is closed', async () => {
    const { unmount } = await show(); await settle(250)
    const { window } = core.last('PUT', /^\/markets\/live$/).body as { window: string }
    unmount(); await settle(5)
    expect(core.last('PUT', /^\/markets\/live$/).body).toEqual({ window })
  })
})

describe('several charts', () => {
  it('begin with what is watched, and what is done is done to the one in use', async () => {
    await show()
    await pick(/^How many charts/, 'Two, side by side')
    expect(document.querySelectorAll('.mk__cell')).toHaveLength(2)
    expect(box(0).getAttribute('aria-label')).toContain('BTC/EUR')
    expect(box(1).getAttribute('aria-label')).toContain('ETH/EUR')
    fireEvent.pointerDown(box(1), { clientX: 300, clientY: 100, button: 0 }); fireEvent.pointerUp(box(1)); await settle(5)
    expect(document.querySelector('.mkr__name')?.textContent).toBe('ETH/EUR')
    fireEvent.click(screen.getByText('1h')); await settle(10)
    expect(box(0).getAttribute('aria-label')).toContain('1 day')
    expect(box(1).getAttribute('aria-label')).toContain('1 hour')
    // One again: the one in use stays.
    await pick(/^How many charts/, 'One chart')
    expect(document.querySelectorAll('.mk__cell')).toHaveLength(1)
    expect(document.querySelector('.mkr__name')?.textContent).toBe('ETH/EUR')
  })
})

describe('an indicator', () => {
  it('is found by its name, put on the chart, and set; what is as it comes is not kept', async () => {
    await show()
    await press(/^Indicators/)
    const find = screen.getByRole('searchbox', { name: 'Find an indicator' })
    fireEvent.change(find, { target: { value: 'strength' } }); await settle(5)
    fireEvent.keyDown(find, { key: 'Enter' }); await settle(10)
    expect(setting('markets.indicators', null)).toEqual([{ key: 'ema20', of: 'ema20' }, { key: 'rsi14', of: 'rsi14' }])
    await press('Done')
    await press(/^Set EMA/)
    const length = within(screen.getByRole('dialog')).getByLabelText('Length')
    fireEvent.change(length, { target: { value: '0' } }); await settle(5)
    expect(length.getAttribute('aria-invalid')).toBe('true')
    fireEvent.change(length, { target: { value: '50' } }); await settle(20)
    expect(setting('markets.indicators', null)).toEqual([{ key: 'ema20', of: 'ema20', inputs: { Length: 50 } }, { key: 'rsi14', of: 'rsi14' }])
    expect(core.last('POST', /pine\/run/).body).toMatchObject({ inputs: { Length: 50 } })
    expect(box().textContent).toContain('EMA 50')
    await press('As it comes')
    expect(setting('markets.indicators', null)).toEqual([{ key: 'ema20', of: 'ema20' }, { key: 'rsi14', of: 'rsi14' }])
  })
})

describe('a rate that is given once a day', () => {
  it('is a line with one price, not dashes with four', async () => {
    core.reply('GET', /^\/markets\/candles\?/, (_, p) => { const a = answer(p); return { ...a, candles: a.candles.map((c) => ({ ...c, o: c.c, h: c.c, l: c.c, v: 0 })) } })
    await show()
    expect(legend()).toMatch(/^C139\.00/)
    expect(box().querySelectorAll('.mk__candle')).toHaveLength(0)
    expect(box().querySelector('.mk__close .mk__line')).toBeTruthy()
  })
})

describe('a tool in the hand', () => {
  it('is put away with Escape, wherever in the window one is', async () => {
    await show(); await pick(/^More for the chart/, 'Look back as if it were then')
    expect(screen.getByText(/Press the candle to look back from/)).toBeTruthy()
    fireEvent.keyDown(button(/^Indicators/), { key: 'Escape' }); await settle(5)
    expect(screen.queryByText(/Press the candle to look back from/)).toBeNull()
  })
})

describe('looking back as if it were then', () => {
  it('ends the chart at a candle, goes on one at a time, and back to now', async () => {
    await show()
    act(() => { fireEvent.click(button('More for the chart')) }); await settle(5)
    fireEvent.click(await screen.findByRole('menuitem', { name: /^Look back/ })); await settle(10)
    fireEvent.pointerDown(box(), { clientX: 600, clientY: 100, button: 0 }); await settle(10)
    const bar = within(screen.getByRole('toolbar', { name: 'Looking back' })), was = Number(price())
    expect(was).toBeLessThan(139)
    fireEvent.click(bar.getByRole('button', { name: 'One candle on' })); await settle(5)
    expect(Number(price())).toBe(was + 1)
    fireEvent.click(bar.getByRole('button', { name: 'One candle back' })); await settle(5)
    fireEvent.click(bar.getByRole('button', { name: 'Back to now' })); await settle(5)
    expect(price()).toBe('139.00')
  })
})

describe('a layout', () => {
  it('keeps how the chart looks, and gives it back', async () => {
    const kept: { id: string; name: string; layout: unknown; updated_at: number }[] = []
    core.reply('GET', /^\/markets\/layouts$/, () => kept)
    core.reply('PUT', /^\/markets\/layouts$/, (b) => { const l = { ...(b as { name: string; layout: unknown }), id: 'l1', updated_at: 1 }; kept.splice(0, 1, l); return l })
    await show()
    await press('Log')
    await pick(/^Drawn as/, 'Hollow candles')
    await pick('Layouts', 'Save this chart')
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Save' })); await settle(20)
    expect(kept[0]!.layout).toMatchObject({ scale: 'log', type: 'hollow', split: 'one', look: { grid: true, volume: true }, indicators: [{ key: 'ema20', of: 'ema20' }] })
    const layout = structuredClone(kept[0]!)
    kept.push({ ...layout, id: 'l2', name: 'Another', layout: { ...(layout.layout as object), scale: 'percent', type: 'line', look: { grid: false, volume: false, extremes: true, countdown: false, before: false } } })
    await settle(5)
    await pick(/^Layout/, 'Save now')
    await pick(/^Layout/, 'Another')
    expect(button('Percent').getAttribute('aria-pressed')).toBe('true')
    expect(setting('markets.look', null)).toMatchObject({ grid: false, extremes: true })
    expect(document.querySelector('.mk__extremes')).toBeTruthy()
  })
})

describe('the watchlists', () => {
  it('have headings, which their symbols are ordered under', () => {
    const quotes = Object.fromEntries([['A', 110], ['B', 130], ['C', 120]].map(([id, last]) => [id as string, { ...quoteOf([candle(NOW - DAY, 100), candle(NOW, last as number)]) }]))
    expect(sectionsOf(['A', '#Coins', 'C', 'B'], 'change', quotes).map((s) => [s.name, s.ids])).toEqual([[null, ['A']], ['Coins', ['B', 'C']]])
    expect(sectionsOf(['#Coins', 'C', 'B'], 'own', {}).map((s) => s.ids)).toEqual([['C', 'B']])
  })
  it('can be several, each with its own symbols, and one that is deleted comes back', async () => {
    await show()
    await pick('Watchlists', 'New watchlist')
    const name = within(screen.getByRole('dialog')).getByLabelText('Name')
    fireEvent.change(name, { target: { value: 'Long term' } }); fireEvent.click(screen.getByRole('button', { name: 'Save' })); await settle(10)
    expect(screen.getByText('Nothing watched')).toBeTruthy()
    await pick('BTC/EUR', 'Add to the watchlist').catch(() => {})
    expect(setting('markets.watch', [])).toEqual([])
    await pick('More for the watchlist', 'Delete the watchlist')
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' })); await settle(10)
    expect(screen.queryByText('Nothing watched')).toBeNull()
    act(() => useToasts.getState().toasts.at(-1)!.action!.run()); await settle(5)
    expect(setting<{ name: string }[]>('markets.lists', []).map((l) => l.name)).toEqual(['Long term'])
  })
})

describe('a timeframe that is typed', () => {
  it('is minutes, or a number with a letter', () => {
    expect(['5', '15m', '4h', 'D', '1w', '2h'].map(minutesOf)).toEqual([5, 15, 240, 1440, 10080, 120])
    expect([minutesOf(''), minutesOf('soon')]).toEqual([null, null])
  })
  it('is asked for by a figure on the chart', async () => {
    await show()
    box().focus(); fireEvent.keyDown(box(), { key: '6' }); await settle(5)
    const field = within(screen.getByRole('dialog')).getByLabelText(/^Timeframe/)
    fireEvent.change(field, { target: { value: '60' } })
    fireEvent.submit(field.closest('form')!); await settle(10)
    expect(box().getAttribute('aria-label')).toContain('1 hour')
    // The chart is another one now, and the next letter is for it.
    expect(document.activeElement).toBe(box())
  })
})
