/* Dates, times and sizes: one way to write each, on every screen. */
import { describe, expect, it } from 'vitest'
import { ago, candleTime, clock, count, dayMonth, dayOf, daysAgo, fullDay, length, longTime, memory, moment, plural, shortSize, shortTime, stamp } from '@/ui/format'

const at = (y: number, m: number, d: number, h = 0, min = 0) => new Date(y, m - 1, d, h, min).getTime()
const now = at(2026, 12, 29, 12)
const MIN = 60_000, HOUR = 60 * MIN, DAY = 24 * HOUR

describe('when something was', () => {
  it('is a day in our words and a time of 24 hours, never American', () => {
    expect(clock(at(2026, 12, 26, 3, 29))).toBe('03:29')
    expect(clock(at(2026, 12, 26, 0, 5))).toBe('00:05')
    expect(clock(at(2026, 12, 26, 23, 5))).toBe('23:05')
    expect(fullDay(at(2026, 12, 3))).toBe('3 Dec 2026')
    expect(longTime(at(2026, 12, 26, 3, 29))).toBe('Saturday 26 December 2026 at 03:29')
    expect([dayMonth(at(2026, 12, 3), now), dayMonth(at(2027, 1, 3), now)]).toEqual(['3 December', '3 January 2027'])
  })
  it('is called by its name where it has one', () => {
    expect([now, now - DAY, now + DAY].map((t) => dayOf(t, now))).toEqual(['Today', 'Yesterday', 'Tomorrow'])
    expect(dayOf(at(2026, 12, 26, 3, 29), now)).toBe('Saturday 26 December')
    expect(dayOf(at(2026, 11, 26, 9), now)).toBe('Thursday 26 November')
    expect(dayOf(at(2025, 1, 3, 9), now)).toBe('Friday 3 January 2025')
    // By the calendar: last night is yesterday, an hour ago or not.
    expect(daysAgo(at(2026, 12, 28, 23, 59), at(2026, 12, 29, 0, 1))).toBe(1)
  })
  it('is short at the end of a row, with its time where that is asked for', () => {
    expect([at(2026, 12, 29, 9, 4), at(2026, 12, 25, 9), at(2026, 12, 3), at(2025, 12, 3)].map((t) => shortTime(t, now))).toEqual(['09:04', 'Fri', '3 Dec', '3 Dec 2025'])
    expect([at(2026, 12, 29, 9, 4), at(2026, 12, 25, 9)].map((t) => stamp(t, now))).toEqual(['09:04', 'Fri, 09:00'])
  })
  it('is said within a sentence with a small letter', () => {
    const nine = new Date(); nine.setDate(nine.getDate() + 1); nine.setHours(9, 30, 0, 0)
    expect([moment(nine.getTime()), moment(nine.getTime(), true)]).toEqual(['Tomorrow at 09:30', 'tomorrow at 09:30'])
  })
  it('is how long ago for a week, then the day', () => {
    expect([20_000, 12 * MIN, HOUR, 3 * HOUR, 2 * DAY, 26 * DAY].map((t) => ago(now - t, now))).toEqual(['just now', '12 minutes ago', '1 hour ago', '3 hours ago', '2 days ago', '3 Dec'])
  })
  it('has its time on a chart only where candles are shorter than a day', () => {
    expect([candleTime(at(2026, 12, 3, 14, 5), 5), candleTime(at(2026, 12, 3), 1440)]).toEqual(['3 Dec 2026, 14:05', '3 Dec 2026'])
  })
  it('is nothing where there is no such moment', () => {
    expect([clock(NaN), fullDay(Infinity), length(null), length(NaN)]).toEqual(['', '', '', ''])
  })
})

it('how long, how large and how many', () => {
  expect([7, 750, 3750].map(length)).toEqual(['0:07', '12:30', '1:02:30'])
  expect([812, 1229, 340 * 1024 ** 2, 2.5 * 1024 ** 3].map(shortSize)).toEqual(['812 B', '1.2 KB', '340 MB', '2.5 GB'])
  expect(memory(5)).toBe('5.0 GB')
  expect([count(12_340), count(1.5, 2), count(0.123456, 0, 6)]).toEqual(['12,340', '1.50', '0.123456'])
  expect([plural(1, 'file'), plural(1200, 'file'), plural(2, 'reply', 'replies')]).toEqual(['1 file', '1,200 files', '2 replies'])
})
