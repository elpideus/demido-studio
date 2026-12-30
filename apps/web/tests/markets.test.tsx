/* The chart: a symbol's candles are never under another symbol's name. */
import { beforeEach, describe, expect, it } from 'vitest'
import { fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { Markets } from '@/features/markets'
import { BREAKS, FakeCore, LATER, settle } from './fake-core'

let core: FakeCore
const symbols = ['BTC/EUR', 'ETH/EUR'].map((id) => ({ id, name: id, kind: 'crypto', intervals: [60, 1440] }))
const candles = (symbol: string, c: number) => ({ symbol, interval: 1440, from: 'Kraken', age_ms: 0, candles: Array.from({ length: 30 }, (_, i) => ({ t: i * 86_400_000, o: c, h: c, l: c, c, v: 1 })) })
const chart = (id: string) => new RegExp(`/markets/candles\\?symbol=${encodeURIComponent(id)}&interval=60$`)
const price = () => document.querySelector('.mkr__price')?.textContent

beforeEach(() => {
  core = new FakeCore()
  localStorage.setItem('demido.markets.symbol', 'BTC/EUR')
  core.reply('GET', /^\/markets\/(built-in|history|alerts|layouts|scripts)$/, () => [])
  core.reply('GET', /^\/markets\/symbols$/, () => symbols)
  core.reply('GET', /^\/markets\/stocks$/, () => ({ key: null, asked_this_hour: 0, per_hour: 50 }))
  core.reply('GET', /interval=1440/, (_, p) => candles(p, 1))
})

describe('the chart', () => {
  it('shows the prices of the symbol it names, when answers come in the wrong order', async () => {
    render(<MemoryRouter><Markets /></MemoryRouter>); await settle(5)
    core.reply('GET', /interval=60$/, () => LATER)
    fireEvent.click(screen.getByText('1h')); await settle(5)
    const slow = core.last('GET', chart('BTC/EUR'))
    fireEvent.click(document.querySelectorAll<HTMLElement>('.mkr__row')[1]); await settle(5)
    expect(document.querySelector('.mkr__name')?.textContent).toContain('ETH/EUR')
    await core.last('GET', chart('ETH/EUR')).answer(candles('ETH/EUR', 222))
    expect(price()).toBe('222.00')
    await slow.answer(candles('BTC/EUR', 111))
    expect(price()).toBe('222.00')
  })

  it('keeps the last prices when the feed does not answer, and says so', async () => {
    render(<MemoryRouter><Markets /></MemoryRouter>); await settle(5)
    const before = price()
    core.reply('GET', /interval=1440/, () => BREAKS)
    core.reply('GET', /fresh=true$/, () => candles('BTC/EUR', 5))
    fireEvent.click(screen.getByRole('button', { name: 'More for the chart' })); await settle(5)
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Ask the feed again' })); await settle(5)
    expect(price()).toBe(before)
    expect(screen.getByText('Not updated')).toBeTruthy()
  })
})

describe('a layout that was open', () => {
  const kept = (interval: number) => ({ id: 'l1', name: 'Mine', layout: { symbol: 'ETH/EUR', interval, type: 'candles', on: [], compare: [], whole: false, drawings: {} } })
  beforeEach(() => {
    localStorage.setItem('demido.markets.layout', JSON.stringify('l1'))
    localStorage.removeItem('demido.markets.interval')
    core.reply('GET', /interval=60$/, (_, p) => candles(p, 60))
    core.reply('GET', /^\/markets\/layouts$/, () => [kept(60)])
    core.reply('PUT', /^\/markets\/layouts$/, (b) => b)
  })

  it('is what Markets opens on: its symbol and its timeframe', async () => {
    render(<MemoryRouter><Markets /></MemoryRouter>); await settle(20)
    expect(document.querySelector('.mkr__name')?.textContent).toContain('ETH/EUR')
    expect(core.all('GET', chart('ETH/EUR')).length).toBeGreaterThan(0)
    expect(core.all('PUT', /layouts/)).toHaveLength(0)
  })

  it('gives way to a symbol asked for', async () => {
    render(<MemoryRouter initialEntries={['/markets?symbol=BTC%2FEUR']}><Markets /></MemoryRouter>); await settle(20)
    expect(document.querySelector('.mkr__name')?.textContent).toContain('BTC/EUR')
  })

  it('keeps a change made just before Markets is closed', async () => {
    const { unmount } = render(<MemoryRouter><Markets /></MemoryRouter>); await settle(20)
    fireEvent.click(screen.getAllByText('1D')[0]); await settle(5)
    unmount(); await settle()
    const put = core.all('PUT', /layouts/)
    expect(put).toHaveLength(1)
    expect((put[0].body as { layout: { interval: number } }).layout.interval).toBe(1440)
  })
})
