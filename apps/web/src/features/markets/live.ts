/* Prices as they change (M36): the window says which charts and prices it shows, and says so again every half minute while
   it is looked at; the core follows the exchanges' streams for them and tells what changed. */
import { useEffect, useId, useRef, useState } from 'react'
import { coreSend, onCoreEvent } from '@/data/core'
import { readNow } from '@/data/read'
import { useOwnDocument } from '@/ui'
import { candlesAt, type Candle } from './kept'
import { came } from './series'

export interface Chart { symbol: string; interval: number }
export interface Stream { exchange: string; state: 'off' | 'connecting' | 'on' | 'down'; problem: string | null }
export interface LiveNow { streams: Stream[]; charts: Chart[]; prices: string[] }
interface News { candles: { symbol: string; interval: number; candle: Candle }[]; prices: { symbol: string; price: number }[] }

const SAY_MS = 30_000
/** Of this page of Demido: two of them may show Markets. */
const PAGE = Math.random().toString(36).slice(2, 10)
const NOTHING: LiveNow = { streams: [], charts: [], prices: [] }

/** Follows what is shown. `onPrice` is given each price that changed. */
export function useLive(charts: Chart[], prices: string[], onPrice: (symbol: string, price: number) => void) {
  const window = `${PAGE}${useId()}`
  const doc = useOwnDocument()
  const [now, setNow] = useState<LiveNow>(NOTHING)
  const what = JSON.stringify({ charts, prices })
  const tell = useRef(onPrice)
  tell.current = onPrice
  useEffect(() => {
    let over = false
    const say = () => { if (doc.visibilityState !== 'hidden') void coreSend<LiveNow>('PUT', '/markets/live', { window, ...(JSON.parse(what) as object) }).then((n) => { if (!over && n?.charts) setNow(n) }, () => { if (!over) setNow(NOTHING) }) }
    // Going through a list with the arrows asks once, for the last one.
    const soon = setTimeout(say, 200), every = setInterval(say, SAY_MS)
    doc.addEventListener('visibilitychange', say)
    return () => { over = true; clearTimeout(soon); clearInterval(every); doc.removeEventListener('visibilitychange', say) }
  }, [what, doc, window])
  // Closed: nobody looks from here any more.
  useEffect(() => () => void coreSend('PUT', '/markets/live', { window }).catch(() => {}), [window])
  useEffect(() => {
    const off = [
      onCoreEvent('markets.streams', (e) => { const n = e.data as unknown as LiveNow; if (n.charts) setNow(n) }),
      onCoreEvent('markets.live', (e) => {
        const n = e.data as unknown as News
        for (const c of n.candles ?? []) { if (!came(c.symbol, c.interval, c.candle)) void readNow(`candles/${candlesAt(c.symbol, c.interval, false)}`); tell.current(c.symbol, c.candle.c) }
        for (const p of n.prices ?? []) tell.current(p.symbol, p.price)
      }),
    ]
    return () => off.forEach((f) => f())
  }, [])
  return now
}
export const follows = (now: LiveNow, symbol: string, interval: number) => now.charts.some((c) => c.symbol === symbol && c.interval === interval)
