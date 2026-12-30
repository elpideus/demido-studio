/* Alerts of every kind, as the core is told of them; finding a symbol among all there are; and what can be done with a
   drawing. */
import { beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { setSetting } from '@/data/settings'
import { useToasts } from '@/data/toasts'
import { Markets } from '@/features/markets'
import { wordsOf } from '@/features/markets/alerts'
import { forgetWorked } from '@/features/markets/indicators'
import type { Alert } from '@/features/markets/kept'
import { forgetSeries } from '@/features/markets/series'
import { FakeCore, settle } from './fake-core'

const DAY = 86_400_000, NOW = Math.floor(Date.now() / DAY) * DAY
const symbol = (id: string, name: string, kind = 'crypto', exchange = 'Kraken') => ({ id, name, kind, exchange, from: exchange, intervals: kind === 'currency' ? [1440] : [60, 1440] })
const own = [symbol('BTC/EUR', 'Bitcoin in euros'), symbol('EUR/USD', 'Euro in dollars', 'currency', 'European Central Bank')]
const row = Array.from({ length: 40 }, (_, i) => ({ t: NOW - (39 - i) * DAY, o: 100, h: 110, l: 90, c: 100 + i, v: 5 }))
const alert = (more: Partial<Alert> = {}): Alert => ({ id: 'a1', symbol: 'BTC/EUR', kind: 'price', about: {}, price: 120, direction: 'cross', every_time: false, message: '', state: 'on', ends_at: null, note: null, last_price: null, last_value: null, checked_at: null, fired: 0, fired_at: null, created_at: 1, ...more })
const rsi = { id: 'rsi14', name: 'Relative strength (RSI)', kind: 'momentum', about: '', source: 'indicator("RSI")' }

let core: FakeCore
const show = async () => { const r = render(<MemoryRouter><Markets /></MemoryRouter>); await settle(5); return r }
const press = async (name: string | RegExp) => { fireEvent.click(screen.getAllByRole('button', { name })[0]!); await settle(10) }
const dialog = () => within(screen.getByRole('dialog'))
/** Takes an entry of one of the dialog's choices. */
const take = async (name: string, entry: string) => { const box = dialog().getByRole('combobox', { name }) as HTMLSelectElement; fireEvent.change(box, { target: { value: [...box.options].find((o) => o.textContent === entry)!.value } }); await settle(10) }
const set = async () => { fireEvent.click(dialog().getByRole('button', { name: 'Set the alert' })); await settle(10); return core.last('POST', /alerts$/).body as Record<string, unknown> }
const drawn = () => (JSON.parse(localStorage.getItem('demido.markets.drawn') ?? '{}') as Record<string, Record<string, unknown>[]>)['BTC/EUR'] ?? []
const box = () => document.querySelector<HTMLElement>('.mk__box')!

beforeEach(() => {
  core = new FakeCore()
  localStorage.clear()
  localStorage.setItem('demido.markets.symbol', 'BTC/EUR')
  for (const s of ['markets.indicators', 'markets.scale', 'markets.watch', 'markets.tools']) setSetting(s, undefined)
  useToasts.setState({ toasts: [] })
  forgetSeries(); forgetWorked()
  globalThis.ResizeObserver = class { constructor(private how: ResizeObserverCallback) {} observe(el: Element) { this.how([{ target: el, contentRect: { width: 800, height: 500 } } as unknown as ResizeObserverEntry], this as unknown as ResizeObserver) } unobserve() {} disconnect() {} } as unknown as typeof ResizeObserver
  core.reply('GET', /^\/markets\/(history|alerts|layouts|scripts)$/, () => [])
  core.reply('GET', /^\/markets\/built-in$/, () => [rsi])
  core.reply('GET', /^\/markets\/symbols$/, () => own)
  core.reply('GET', /^\/markets\/stocks$/, () => ({ key: null, asked_this_hour: 0, per_hour: 50 }))
  core.reply('GET', /^\/markets\/candles\?/, () => ({ symbol: 'BTC/EUR', interval: 1440, from: 'Kraken', age_ms: 0, candles: row }))
  core.reply('GET', /^\/markets\/candles\/older/, () => ({ symbol: 'BTC/EUR', interval: 1440, candles: [], from: 'Coinbase', first: true, note: null }))
  core.reply('PUT', /^\/markets\/live$/, () => ({ streams: [], charts: [], prices: [] }))
  core.reply('POST', /^\/markets\/alerts$/, (b) => ({ ...alert(), ...(b as object) }))
  core.reply('POST', /^\/markets\/pine\/run$/, () => ({ ran: { title: 'RSI', overlay: false, plots: [{ title: 'RSI', color: '#88f', style: 'line', width: 1, values: row.map(() => 55) }, { title: 'Mean', color: '#8f8', style: 'line', width: 1, values: row.map(() => 50) }], hlines: [], strategy: null, inputs: [{ name: 'Length', kind: 'int', value: 14, default: 14, min: 1, max: 500, step: 1, options: [] }] }, error: null, times: row.map((c) => c.t) }))
})

describe('an alert', () => {
  it('on how far it moved', async () => {
    await show(); await press(/^New alert/)
    await take('Tell me about', 'Change in percent')
    await take('When it is', 'Down')
    fireEvent.change(dialog().getByLabelText('Percent'), { target: { value: '7,5' } })
    await take('Over', 'In a week')
    expect(await set()).toMatchObject({ kind: 'percent', about: { over: 10080 }, price: 7.5, direction: 'down', every_time: false, ends_at: null })
  })
  it('on how much is traded, every time, until a day', async () => {
    await show(); await press(/^New alert/)
    await take('Tell me about', 'How much is traded')
    fireEvent.click(dialog().getByRole('radio', { name: 'Every time' }))
    await take('Until', 'In a week')
    const body = await set()
    expect(body).toMatchObject({ kind: 'volume', about: { interval: 1440, usual: true, at_close: true }, price: 3, direction: 'up', every_time: true })
    expect((body.ends_at as number) - Date.now()).toBeGreaterThan(6.9 * DAY)
  })
  it('on an indicator set in its own way, against one of its own lines', async () => {
    await show(); await press(/^New alert/)
    await take('Tell me about', 'Indicator'); await settle(230)
    fireEvent.change(dialog().getByLabelText('Length'), { target: { value: '21' } }); await settle(230)
    await take('What it crosses', 'Mean')
    fireEvent.click(dialog().getByRole('switch', { name: 'Only once the candle has closed' }))
    expect(await set()).toMatchObject({ kind: 'indicator', about: { script: 'rsi14', line: 'RSI', against: 'Mean', interval: 1440, at_close: false, inputs: { Length: 21 } }, direction: 'cross' })
  })
  it('that ended, or waits, says so in its row', async () => {
    core.reply('GET', /^\/markets\/alerts$/, () => [alert({ state: 'ended' }), alert({ id: 'a2', kind: 'percent', about: { over: 1440 }, price: 5, note: 'It waits: the prices could not be read.' })])
    await show()
    expect(screen.getByText('ended')).toBeTruthy()
    expect(screen.getByText('It waits: the prices could not be read.')).toBeTruthy()
    expect(screen.getByText('Moved 5% today')).toBeTruthy()
  })
  it('is said in few words', () => {
    const named = () => 'RSI'
    expect(wordsOf(alert({ direction: 'up' }), named)).toBe('Crossing up 120.00')
    expect(wordsOf(alert({ kind: 'volume', about: { interval: 60, usual: true }, price: 3 }), named)).toBe('Traded 3 times the usual, 1 hour')
    expect(wordsOf(alert({ kind: 'indicator', about: { script: 'rsi14', line: 'RSI', interval: 240 }, price: 70, direction: 'up' }), named)).toBe('RSI crossing up 70, 4 hours')
    expect(wordsOf(alert({ kind: 'indicator', about: { script: 'macd', line: 'Signal', against: 'MACD', interval: 240 } }), () => 'MACD 12')).toBe('Signal of MACD 12 crossing MACD, 4 hours')
  })
})

describe('finding a symbol among all there are', () => {
  beforeEach(() => core.reply('GET', /^\/markets\/search\?/, (_, p) => {
    const q = new URLSearchParams(p.split('?')[1]), all = [symbol('AAPLx/USD', 'Apple in dollars, a token of the share', 'token'), symbol('XAU/USD', 'Gold in dollars', 'metal', 'Central banks')]
    const symbols = all.filter((s) => (!q.get('kind') || s.kind === q.get('kind')) && (!q.get('exchange') || s.exchange === q.get('exchange')) && `${s.id} ${s.name}`.toLowerCase().includes((q.get('q') ?? '').toLowerCase()))
    return { symbols, total: symbols.length, kinds: ['crypto', 'currency', 'metal', 'token'], exchanges: ['Kraken', 'Central banks'], problem: null }
  }))
  const finder = () => screen.getByRole('combobox', { name: /symbol/i })
  const hits = () => screen.getAllByRole('option').map((o) => o.querySelector('.d-mono')!.textContent)
  it('by its name, its kind and its exchange', async () => {
    await show()
    fireEvent.focus(finder()); await settle(5)
    expect(hits()).toEqual(['BTC/EUR', 'EUR/USD'])
    fireEvent.change(finder(), { target: { value: 'apple' } }); await settle(200)
    expect(hits()).toEqual(['AAPLx/USD'])
    fireEvent.change(finder(), { target: { value: '' } })
    fireEvent.click(within(screen.getByRole('group', { name: 'Which symbols' })).getByRole('button', { name: 'Metals' })); await settle(200)
    expect(core.last('GET', /search/).path).toContain('kind=metal')
    expect(hits()).toEqual(['XAU/USD'])
    fireEvent.keyDown(finder(), { key: 'Enter' }); await settle(10)
    expect(document.querySelector('.mkr__name')?.textContent).toBe('XAU/USD')
    // It is known from now on, with its name.
    expect((JSON.parse(localStorage.getItem('demido.markets.stocks')!) as { id: string }[]).map((s) => s.id)).toContain('XAU/USD')
  })
  it('says when nothing has the name', async () => {
    await show()
    fireEvent.change(finder(), { target: { value: 'zzz' } }); await settle(200)
    expect(screen.getByText(/No symbol matches/)).toBeTruthy()
  })
})

describe('a drawing', () => {
  const at = (type: string, x: number, y: number) => fireEvent[type as 'pointerDown'](box(), { clientX: x, clientY: y, button: 0, pointerId: 1 })
  const line = { id: 1, type: 'trend', a: { t: NOW - 30 * DAY, p: 105 }, b: { t: NOW - 5 * DAY, p: 130 } }
  const choose = async () => { fireEvent.pointerDown(document.querySelector('[data-drawing="1"] .mk__hit')!, { clientX: 500, clientY: 200, button: 0, pointerId: 1 }); act(() => void fireEvent.pointerUp(box(), { pointerId: 1 })); await settle(5) }
  it('is drawn, given a colour and a width, locked, and copied', async () => {
    await show()
    await press('Trend line')
    at('pointerDown', 420, 300); at('pointerMove', 560, 200); at('pointerUp', 560, 200); await settle(10)
    expect(drawn()).toHaveLength(1)
    const bar = () => within(screen.getByRole('toolbar', { name: /what to do with it/ }))
    fireEvent.click(bar().getByRole('button', { name: 'Colour' })); await settle(5)
    fireEvent.click([...document.querySelectorAll('[role^="menuitem"]')].find((i) => i.textContent === 'Pink')!); await settle(10)
    expect(drawn()[0]).toMatchObject({ type: 'trend', style: { colour: 'var(--mk-pink)' } })
    fireEvent.click(bar().getByRole('button', { name: /^Lock/ })); await settle(5)
    expect(drawn()[0]).toMatchObject({ locked: true })
    fireEvent.click(bar().getByRole('button', { name: 'Duplicate' })); await settle(5)
    expect(drawn()).toHaveLength(2)
    expect(drawn()[1]).not.toHaveProperty('locked', true)
  })
  it('of words asks for them, and is changed by them', async () => {
    await show()
    fireEvent.keyDown(box(), { code: 'KeyN', key: 'n', altKey: true }); await settle(5)
    at('pointerDown', 500, 200); await settle(10)
    fireEvent.change(dialog().getByLabelText(/^Words/), { target: { value: 'The top' } })
    fireEvent.click(dialog().getByRole('button', { name: 'Put it there' })); await settle(10)
    expect(drawn()).toMatchObject([{ type: 'text', text: 'The top' }])
    expect(box().querySelector('.mk__text')?.textContent).toBe('The top')
  })
  it('that is a line can have an alert, which goes along with it', async () => {
    localStorage.setItem('demido.markets.drawn', JSON.stringify({ 'BTC/EUR': [line] }))
    await show(); await choose()
    await press('Alert when the price crosses it…')
    expect(await set()).toMatchObject({ kind: 'line', about: { points: [line.a, line.b] }, direction: 'cross' })
  })
})
