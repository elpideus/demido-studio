/* A drawing stays at its time and price, whatever candles are under it (src/features/markets/drawings.ts). */
import { describe, expect, it } from 'vitest'
import { byTime, mended, onCandles, placeOf, timeAt } from '@/features/markets/drawings'

const HOUR = 3_600_000
const start = Date.UTC(2026, 0, 5)
const candles = (n: number, minutes: number, from = start) => Array.from({ length: n }, (_, i) => from + i * minutes * 60_000)
const daily = candles(30, 1440)
const hourly = candles(720, 60)

describe('a drawing', () => {
  const line = byTime([{ id: 1, type: 'trend', a: { i: 3, p: 10 }, b: { i: 7.5, p: 20 } }], [], daily, 1440)

  it('is at the same time on another timeframe', () => {
    const [on] = onCandles(line, hourly, 60)
    expect(hourly[on.a.i]).toBe(daily[3])
    expect(on.b.i).toBeCloseTo(7.5 * 24)
    expect([on.a.p, on.b.p]).toEqual([10, 20])
  })

  it('stays where it is when new candles come and old ones go', () => {
    const later = candles(30, 1440, start + 24 * HOUR)
    expect(onCandles(line, later, 1440)[0].a.i).toBeCloseTo(2)
  })

  it('is where it was drawn, also before the first candle and after the last', () => {
    for (const i of [-4, 0, 0.25, 12.8, 29, 35.5]) expect(placeOf(timeAt(i, daily, 1440), daily, 1440)).toBeCloseTo(i)
  })

  it('is not moved by drawing another', () => {
    const now = [...onCandles(line, hourly, 60), { id: 2, type: 'hline' as const, a: { i: 1, p: 1 }, b: { i: 1, p: 1 } }]
    expect(byTime(now, line, hourly, 60)[0]).toBe(line[0])
  })
})

describe('drawings kept by position, from before', () => {
  const old = { 'BTC/EUR': [{ id: 1, type: 'hline' as const, a: { i: 2, p: 5 }, b: { i: 2, p: 5 } }], 'ETH/EUR': [{ id: 2, type: 'hline' as const, a: { i: 2, p: 5 }, b: { i: 2, p: 5 } }] }

  it('get their time from the layout that says which candles they are on; the others are counted', async () => {
    const { drawn, lost } = await mended(old, { symbol: 'BTC/EUR', interval: 1440 }, async () => daily)
    expect(drawn['BTC/EUR'][0].a).toEqual({ t: daily[2], p: 5 })
    expect([Object.keys(drawn), lost]).toEqual([['BTC/EUR'], 1])
  })

  it('are not touched when the candles could not be read', async () => {
    await expect(mended(old, { symbol: 'BTC/EUR', interval: 1440 }, async () => { throw new Error('no network') })).rejects.toThrow('no network')
  })
})
