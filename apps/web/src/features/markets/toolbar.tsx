/* What the chart shows, along its top: the symbol, the timeframe, the kind of chart, indicators, other symbols, the kept
   history. What does not fit is folded: first the words, then the timeframes into one button, then the rest into "…". */
import type { RefObject } from 'react'
import { ArrowDownToLine, Camera, CandlestickChart, ChartCandlestick, ChartSpline, ChevronDown, CirclePlus, Code, Ellipsis, History, Keyboard, LineChart, RefreshCw, SlidersHorizontal, type LucideIcon } from 'lucide-react'
import { Button, Icon, Menu, Segmented, Tip, type MenuEntry } from '@/ui'
import { count } from '@/ui/format'
import { useRoom } from '@/ui/room'
import { FindSymbol, type Typed } from './find'
import { csvHref, day, labelOf, longOf, TYPES, type ChartType } from './kept'
import type { Market } from './market'

/** The ones at hand; the others are in the menu after them, as TradingView keeps favourites. */
const QUICK = [5, 15, 60, 240, 1440, 10080]
const TYPE_ICON: Record<ChartType, LucideIcon> = { candles: ChartCandlestick, bars: CandlestickChart, line: LineChart, area: LineChart, heikin: ChartCandlestick }

export interface Asks { onStocks: () => void; onHistory: () => void; onCompare: () => void; onPicture: () => void; onKeys: () => void; onColours: () => void }

export function Toolbar({ m, box, typed, onStocks, onHistory, onCompare, onPicture, onKeys, onColours }: Asks & { m: Market; box: RefObject<HTMLInputElement | null>; typed: Typed | null }) {
  const [bar, { w }] = useRoom<HTMLDivElement>()
  const words = w >= 67, some = w >= 53, row = w >= 47, all = w >= 33
  const { intervals, interval, type, kept, overHistory } = m
  const quick = intervals.length <= 6 ? intervals : intervals.filter((i) => QUICK.includes(i))
  const frames: MenuEntry[] = [{ kind: 'label', label: 'Each candle is' }, ...intervals.map((i) => ({ label: longOf(i), hint: labelOf(i), checked: i === interval, onSelect: () => m.setTimeframe(i) }))]
  const past: MenuEntry[] = [
    { label: 'The feed’s newest candles', checked: !overHistory, onSelect: () => m.setWhole(false) },
    { label: kept ? `All ${count(kept.count)} kept, from ${day(kept.first)}` : 'Kept history: none at this timeframe', checked: overHistory, disabled: !kept, onSelect: () => m.setWhole(true) },
    { kind: 'sep' },
    { label: 'Download and manage…', lead: <Icon icon={History} size="sm" />, onSelect: onHistory },
    ...(kept ? [{ label: 'Save as a CSV file', lead: <Icon icon={ArrowDownToLine} size="sm" />, onSelect: () => { location.assign(csvHref(m.symbol, interval)) } } as MenuEntry] : []),
  ]
  const more: MenuEntry[] = [
    ...(all ? [] : [{ label: 'Compare…', lead: <Icon icon={CirclePlus} size="sm" />, hint: m.compare.length || undefined, onSelect: onCompare }, { kind: 'more', label: 'History', lead: <Icon icon={History} size="sm" />, hint: overHistory ? 'kept' : undefined, items: past }, { kind: 'sep' }] as MenuEntry[]),
    { label: 'Ask the feed again', lead: <Icon icon={RefreshCw} size="sm" />, onSelect: () => void m.readFresh() },
    { label: 'Save a picture of the chart', lead: <Icon icon={Camera} size="sm" />, disabled: !m.candles.length, onSelect: onPicture },
    { kind: 'sep' },
    { label: 'Candle colours…', lead: <Icon icon={SlidersHorizontal} size="sm" />, onSelect: onColours },
    { label: 'Keys for the chart', lead: <Icon icon={Keyboard} size="sm" />, onSelect: onKeys },
  ]
  return (
    <div ref={bar} className="mkr__bar" role="toolbar" aria-label="What the chart shows" data-small={all ? undefined : ''}>
      <FindSymbol m={m} box={box} typed={typed} onStocks={onStocks} />
      {row ? (
        <>
          <Segmented small label="Timeframe" value={quick.includes(interval) ? String(interval) : ''} onChange={(v) => m.setTimeframe(Number(v))} options={quick.map((i) => ({ value: String(i), label: labelOf(i) }))} />
          {quick.length < intervals.length && <Menu items={frames} trigger={<Button size="sm" variant="ghost" pressed={!quick.includes(interval)} iconOnly={quick.includes(interval)} aria-label="All timeframes">{!quick.includes(interval) && labelOf(interval)}<Icon icon={ChevronDown} size="sm" /></Button>} />}
        </>
      ) : <Menu items={frames} trigger={<Button size="sm" variant="ghost" aria-label={`Timeframe: ${longOf(interval)}`}><span>{labelOf(interval)}</span><Icon icon={ChevronDown} size="sm" /></Button>} />}
      <Menu items={[{ kind: 'label', label: 'Drawn as' }, ...TYPES.map((t) => ({ label: t.label, checked: t.value === type, onSelect: () => m.setType(t.value) }))]}
        trigger={<Button size="sm" variant="ghost" aria-label={`Drawn as: ${TYPES.find((t) => t.value === type)?.label}`}><Icon icon={TYPE_ICON[type] ?? ChartCandlestick} size="sm" />{words && TYPES.find((t) => t.value === type)?.label}<Icon icon={ChevronDown} size="sm" /></Button>} />
      <Menu trigger={<Button size="sm" variant="ghost" aria-label={`Indicators, ${m.shown.length} on the chart`}><Icon icon={ChartSpline} size="sm" />{some && 'Indicators'}{m.shown.length > 0 && <span className="mkr__n">{m.shown.length}</span>}</Button>}
        items={[{ kind: 'label', label: 'Demido’s own, worked out here' }, ...m.builtIn.map((b) => ({ label: b.name, checked: m.on.includes(b.id), stays: true, onSelect: () => m.turn(b.id) })), { kind: 'sep' }, { label: 'Write or paste a script…', lead: <Icon icon={Code} size="sm" />, onSelect: () => m.setDock('pine') }]} />
      {all && <Tip side="bottom" label="Other symbols over this one, in percent"><Button size="sm" variant="ghost" pressed={m.compare.length > 0} aria-label="Compare" onClick={onCompare}><Icon icon={CirclePlus} size="sm" />{words && 'Compare'}{m.compare.length > 0 && <span className="mkr__n">{m.compare.length}</span>}</Button></Tip>}
      {all && <Menu items={past} trigger={<Button size="sm" variant="ghost" pressed={overHistory} aria-label={overHistory ? 'History: the kept candles are shown' : 'History'}><Icon icon={History} size="sm" />{words && (overHistory ? 'Kept history' : 'History')}</Button>} />}
      <span className="mkr__gap" />
      {all && <Tip side="bottom" label="Ask the feed again"><Button size="sm" variant="ghost" iconOnly aria-label="Ask the feed again" disabled={m.asking} onClick={() => void m.readFresh()}><Icon icon={RefreshCw} size="sm" /></Button></Tip>}
      <Menu align="end" items={all ? more.slice(1) : more} trigger={<Button size="sm" variant="ghost" iconOnly aria-label="More for the chart"><Icon icon={Ellipsis} size="sm" /></Button>} />
    </div>
  )
}
