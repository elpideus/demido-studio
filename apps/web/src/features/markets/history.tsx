/* The history kept on this computer (M24): years of candles, from Coinbase for crypto (Kraken's newest where Coinbase does
   not have the pair), the central banks for currencies, Tiingo for stocks; downloaded, shown on the chart, written out as CSV, forgotten. */
import { useState } from 'react'
import { ChartCandlestick, Download, Ellipsis, History as HistoryIcon, RefreshCw, Trash2 } from 'lucide-react'
import { coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Glyph, Icon, Menu, Segmented, Select, Signal } from '@/ui'
import { count, shortTime } from '@/ui/format'
import { csvHref, day, DAY, labelOf, longOf, type History } from './kept'
import type { Market } from './market'

type Back = '1y' | '3y' | '5y' | 'all'
const BACK: Record<Back, number | null> = { '1y': 365, '3y': 3 * 365, '5y': 5 * 365, all: null }
/** Coinbase gives 300 candles a request, of these lengths; Demido asks 120 at most at a time, four a second. */
const ASKED_AS: Record<number, number> = { 30: 15, 240: 60, 10080: 1440 }
const MOST = 120

export function HistoryDialog({ m, onClose }: { m: Market; onClose: () => void }) {
  const { symbol, sym, histories, intervals } = m
  const [back, setBack] = useState<Back>('1y')
  const [every, setEvery] = useState(intervals.includes(m.interval) ? m.interval : intervals.includes(1440) ? 1440 : intervals[0]!)
  const [busy, setBusy] = useState(false)
  const [last, setLast] = useState<History | null>(null)
  const [forgetting, setForgetting] = useState<History | null>(null)
  const kept = histories.find((h) => h.symbol === symbol && h.interval === every)
  const from = sym?.from ?? 'Coinbase', days = BACK[back]
  const who = sym?.kind === 'stock' ? 'tiingo' : /central bank/i.test(from) ? 'banks' : from.includes('Coinbase') ? 'coinbase' : 'kraken'
  const source = { coinbase: 'Coinbase', kraken: 'Kraken', tiingo: 'Tiingo', banks: from.includes('European') ? 'the European Central Bank' : 'the central banks' }[who]
  const pages = Math.ceil(((days ?? 365 * 12) * 1440) / (ASKED_AS[every] ?? every) / 300)
  const download = async (of: { symbol: string; interval: number }, since: number | null | undefined) => {
    setBusy(true)
    try {
      const h = await coreSend<History>('POST', '/markets/history', { symbol: of.symbol, interval: of.interval, since: since ?? undefined })
      setLast(h)
      m.readHistories()
      toast(`Kept ${count(h.count)} candles of ${h.symbol}, ${longOf(h.interval)}: ${day(h.first)} to ${day(h.last)}.`, undefined, 'task-done')
    } catch (e) { toast(`Not downloaded. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  const forget = async (h: History) => {
    setForgetting(null)
    try { await coreSend('DELETE', `/markets/history?symbol=${encodeURIComponent(h.symbol)}&interval=${h.interval}`); m.readHistories(); toast(`Forgot the history of ${h.symbol}, ${longOf(h.interval)}.`) } catch (e) { toast(`Not forgotten. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const show = (h: History) => { if (h.symbol !== symbol) m.setSymbol(h.symbol); m.setTimeframe(h.interval); m.setWhole(true); onClose() }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`History of ${symbol}`} text={`Years of candles, kept on this computer to look at and to test strategies over. They come from ${source}, and only what is missing is asked for.`} actions={<Button onClick={onClose}>Close</Button>}>
      <div className="mkh">
        <div className="mkh__ask">
          <div className="d-field"><span className="d-field__label">Each candle is</span><Select label="Each candle is" value={String(every)} onChange={(v) => setEvery(Number(v))} options={intervals.map((i) => ({ value: String(i), label: longOf(i) }))} /></div>
          <div className="d-field"><span className="d-field__label">How far back</span><Segmented small label="How far back" value={back} onChange={setBack} options={[{ value: '1y', label: '1 year' }, { value: '3y', label: '3 years' }, { value: '5y', label: '5 years' }, { value: 'all', label: 'All' }]} /></div>
          <Button variant="primary" disabled={busy} onClick={() => void download({ symbol, interval: every }, days == null ? null : Date.now() - days * DAY)}>{busy ? <Glyph name="task-running" busy /> : <Icon icon={Download} size="sm" />}{busy ? 'Downloading…' : kept ? 'Download more' : 'Download'}</Button>
        </div>
        <p className="mkr__said">
          {busy ? `Asking ${source}. A long history can take half a minute.`
            : who === 'coinbase' ? `About ${count(pages)} ${pages === 1 ? 'request' : 'requests'} to Coinbase${pages > MOST ? `. It stops after ${MOST}, and the next download goes on from there` : ''}. No account and no key.`
              : who === 'kraken' ? 'One request to Kraken, which gives only its newest 720 candles of a pair: a longer timeframe goes further back. No account and no key.'
                : who === 'banks' ? `One request for the daily rates of ${source} (through Frankfurter), from ${source.includes('European') ? '1999 on' : 'the first day there is'}.`
                : `One of your 50 requests an hour, for prices adjusted for splits and dividends, from ${every >= 1440 ? 'the first day Tiingo has' : 'Tiingo’s newest couple of thousand candles'}.`}
        </p>
        {last?.stopped_at_limit && <Signal level="note">Stopped after {last.asked} requests, as Demido does each time. Download again to go further back: only what is missing is asked for.</Signal>}
        {kept && kept.missing > 0 && <Signal level="note" actions={<Button size="sm" disabled={busy} onClick={() => void download(kept, kept.first)}>Get the newest</Button>}>Some candles before {day(kept.whole_from)} are missing, so the chart and the tests start there. {source[0]!.toUpperCase() + source.slice(1)} may still have them.</Signal>}

        {histories.length === 0 ? <Empty compact icon={HistoryIcon} title="Nothing kept yet" text="Until then the chart shows the newest candles of the feed." /> : (
          <table className="app-table mkh__table">
            <caption>Kept on this computer</caption>
            <thead><tr><th>Symbol</th><th>Candle</th><th data-num>Candles</th><th>From</th><th>To</th><th data-wide>Source</th><th data-widest>Updated</th><th><span className="d-visually-hidden">What to do with it</span></th></tr></thead>
            <tbody>
              {histories.map((h) => (
                <tr key={`${h.symbol}@${h.interval}`} aria-current={h === kept ? 'true' : undefined}>
                  <th scope="row">{h.symbol}</th><td>{longOf(h.interval)}</td><td data-num>{count(h.count)}</td><td>{day(h.first)}</td><td>{day(h.last)}</td><td data-wide title={h.source}>{h.source.replace('the European Central Bank', 'ECB')}</td><td data-widest>{shortTime(h.updated_at)}</td>
                  <td>
                    <span className="mkh__acts">
                      <Button size="sm" variant="ghost" onClick={() => show(h)}>Show</Button>
                      <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label={`More for ${h.symbol}, ${labelOf(h.interval)}`}><Icon icon={Ellipsis} size="sm" /></Button>} items={[
                        { label: 'Show on the chart', lead: <Icon icon={ChartCandlestick} size="sm" />, onSelect: () => show(h) },
                        { label: 'Get the newest', lead: <Icon icon={RefreshCw} size="sm" />, disabled: busy, onSelect: () => void download(h, h.first) },
                        { label: 'Save as a CSV file', lead: <Icon icon={Download} size="sm" />, onSelect: () => location.assign(csvHref(h.symbol, h.interval)) },
                        { kind: 'sep' },
                        { label: 'Forget…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setForgetting(h) },
                      ]} />
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
      {forgetting && (
        <Dialog open onOpenChange={(o) => !o && setForgetting(null)} title={`Forget ${forgetting.symbol}, ${longOf(forgetting.interval)}?`} text={`${count(forgetting.count)} candles are deleted from this computer. They can be downloaded again.`}
          actions={<><Button onClick={() => setForgetting(null)}>Keep them</Button><Button variant="danger" onClick={() => void forget(forgetting)}>Forget</Button></>} />
      )}
    </Dialog>
  )
}
