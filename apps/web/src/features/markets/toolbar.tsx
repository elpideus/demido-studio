/* What the charts show, along their top: the symbol, the timeframe, the kind of chart, indicators, other symbols, the kept
   history, how many charts. What does not fit is folded: first the words, then the timeframes into one button, then the
   rest into "…". */
import type { RefObject } from 'react'
import { ArrowDownToLine, Camera, CandlestickChart, ChartArea, ChartCandlestick, ChartLine, ChartNoAxesColumn, ChartSpline, ChevronDown, CirclePlus, Columns2, Ellipsis, Eye, Grid2x2, History, Keyboard, LayoutPanelLeft, RefreshCw, Rewind, Rows2, Ruler, SlidersHorizontal, Square, type LucideIcon } from 'lucide-react'
import { Button, Icon, Menu, Segmented, Tip, type MenuEntry } from '@/ui'
import { count } from '@/ui/format'
import { useRoom } from '@/ui/room'
import { FindSymbol, type Typed } from './find'
import { csvHref, day, labelOf, longOf, SPLITS, TYPES, type ChartType, type Look, type PriceScale, type Split } from './kept'
import type { Market } from './market'

/** The ones at hand; the others are in the menu after them, as TradingView keeps favourites. */
const QUICK = [5, 15, 60, 240, 1440, 10080]
const TYPE_ICON: Record<ChartType, LucideIcon> = { candles: ChartCandlestick, hollow: ChartCandlestick, heikin: ChartCandlestick, bars: CandlestickChart, highlow: CandlestickChart, line: ChartLine, step: ChartLine, area: ChartArea, baseline: ChartArea, columns: ChartNoAxesColumn }
const SPLIT_ICON: Record<Split, LucideIcon> = { one: Square, beside: Columns2, over: Rows2, three: LayoutPanelLeft, four: Grid2x2 }
const LOOKS: { id: keyof Look; label: string }[] = [{ id: 'grid', label: 'Grid' }, { id: 'volume', label: 'How much was traded' }, { id: 'extremes', label: 'Highest and lowest' }, { id: 'before', label: 'Yesterday’s close' }, { id: 'countdown', label: 'Time left to the candle' }]
const SCALES: { id: PriceScale; label: string; hint?: string }[] = [{ id: 'normal', label: 'Prices' }, { id: 'log', label: 'Prices, in equal percents', hint: 'Alt+L' }, { id: 'percent', label: 'How far it moved, in percent', hint: 'Alt+P' }, { id: 'indexed', label: 'How far it moved, from 100' }]

/** How the price axis goes: the same in the menu of the chart and of the bar. */
export const scaleItems = (m: Market): MenuEntry[] => SCALES.map((s) => ({ label: s.label, hint: s.hint, checked: m.scale === s.id, onSelect: () => m.setScale(s.id) }))
export const lookItems = (m: Market): MenuEntry[] => LOOKS.map((l) => ({ label: l.label, checked: m.look[l.id], stays: true, onSelect: () => m.setLook({ [l.id]: !m.look[l.id] }) }))

export interface Asks { onStocks: () => void; onHistory: () => void; onCompare: () => void; onIndicators: () => void; onPicture: () => void; onKeys: () => void; onColours: () => void }

export function Toolbar({ m, box, typed, onStocks, onHistory, onCompare, onIndicators, onPicture, onKeys, onColours }: Asks & { m: Market; box: RefObject<HTMLInputElement | null>; typed: Typed | null }) {
  const [bar, { w }] = useRoom<HTMLDivElement>()
  const words = w >= 72, some = w >= 56, row = w >= 50, all = w >= 36
  const { intervals, interval, type, kept, overHistory, split } = m
  const quick = intervals.length <= 6 ? intervals : intervals.filter((i) => QUICK.includes(i))
  const frames: MenuEntry[] = [{ kind: 'label', label: 'Each candle is' }, ...intervals.map((i) => ({ label: longOf(i), hint: labelOf(i), checked: i === interval, onSelect: () => m.setTimeframe(i) }))]
  const past: MenuEntry[] = [
    { label: 'The feed’s candles', checked: !overHistory, onSelect: () => m.setWhole(false) },
    { label: kept ? `All ${count(kept.count)} kept, from ${day(kept.first)}` : 'Kept history: none at this timeframe', checked: overHistory, disabled: !kept, onSelect: () => m.setWhole(true) },
    { kind: 'sep' },
    { label: 'Download and manage…', lead: <Icon icon={History} size="sm" />, onSelect: onHistory },
    ...(kept ? [{ label: 'Save as a CSV file', lead: <Icon icon={ArrowDownToLine} size="sm" />, onSelect: () => { location.assign(csvHref(m.symbol, interval)) } } as MenuEntry] : []),
  ]
  const splits: MenuEntry[] = (Object.keys(SPLITS) as Split[]).map((s) => ({ label: SPLITS[s].label, lead: <Icon icon={SPLIT_ICON[s]} size="sm" />, checked: s === split, onSelect: () => m.setSplit(s) }))
  const more: MenuEntry[] = [
    ...(all ? [] : [{ label: 'Compare…', lead: <Icon icon={CirclePlus} size="sm" />, hint: m.compare.length || undefined, onSelect: onCompare }, { kind: 'more', label: 'History', lead: <Icon icon={History} size="sm" />, hint: overHistory ? 'kept' : undefined, items: past }, { kind: 'more', label: 'How many charts', lead: <Icon icon={SPLIT_ICON[split]} size="sm" />, items: splits }, { kind: 'sep' }] as MenuEntry[]),
    { label: 'Look back as if it were then…', lead: <Icon icon={Rewind} size="sm" />, disabled: !m.candles.length || m.replay.at !== null, onSelect: () => m.setTool('replay') },
    { kind: 'more', label: 'Shown on the chart', lead: <Icon icon={Eye} size="sm" />, items: lookItems(m) },
    { kind: 'more', label: 'The price axis says', lead: <Icon icon={Ruler} size="sm" />, items: scaleItems(m) },
    { label: 'Candle colours…', lead: <Icon icon={SlidersHorizontal} size="sm" />, onSelect: onColours },
    { kind: 'sep' },
    { label: 'Ask the feed again', lead: <Icon icon={RefreshCw} size="sm" />, disabled: m.asking, onSelect: () => void m.readFresh() },
    { label: 'Save a picture of the chart', lead: <Icon icon={Camera} size="sm" />, disabled: !m.candles.length, onSelect: onPicture },
    { label: 'Keys for the chart', lead: <Icon icon={Keyboard} size="sm" />, onSelect: onKeys },
  ]
  const n = m.indicators.length + (m.editor ? 1 : 0), drawnAs = TYPES.find((t) => t.value === type)
  return (
    <div ref={bar} className="mkr__bar" role="toolbar" aria-label="What the chart shows" data-small={all ? undefined : ''}>
      <FindSymbol m={m} box={box} typed={typed} onStocks={onStocks} />
      {row ? (
        <>
          <Segmented small label="Timeframe" value={quick.includes(interval) ? String(interval) : ''} onChange={(v) => m.setTimeframe(Number(v))} options={quick.map((i) => ({ value: String(i), label: labelOf(i) }))} />
          {quick.length < intervals.length && <Menu items={frames} trigger={<Button size="sm" variant="ghost" pressed={!quick.includes(interval)} iconOnly={quick.includes(interval)} aria-label="All timeframes">{!quick.includes(interval) && labelOf(interval)}<Icon icon={ChevronDown} size="sm" /></Button>} />}
        </>
      ) : <Menu items={frames} trigger={<Button size="sm" variant="ghost" aria-label={`Timeframe: ${longOf(interval)}`}><span>{labelOf(interval)}</span><Icon icon={ChevronDown} size="sm" /></Button>} />}
      <Menu items={[{ kind: 'label', label: 'Drawn as' }, ...TYPES.map((t) => ({ label: t.label, lead: <Icon icon={TYPE_ICON[t.value]} size="sm" />, checked: t.value === type, onSelect: () => m.setType(t.value) }))]}
        trigger={<Button size="sm" variant="ghost" aria-label={`Drawn as: ${drawnAs?.label}`}><Icon icon={TYPE_ICON[type] ?? ChartCandlestick} size="sm" />{words && drawnAs?.label}<Icon icon={ChevronDown} size="sm" /></Button>} />
      <Button size="sm" variant="ghost" aria-label={`Indicators, ${n} on the chart`} onClick={onIndicators}><Icon icon={ChartSpline} size="sm" />{some && 'Indicators'}{n > 0 && <span className="mkr__n">{n}</span>}</Button>
      {all && <Tip side="bottom" label="Other symbols over this one, in percent"><Button size="sm" variant="ghost" pressed={m.compare.length > 0} aria-label="Compare" onClick={onCompare}><Icon icon={CirclePlus} size="sm" />{words && 'Compare'}{m.compare.length > 0 && <span className="mkr__n">{m.compare.length}</span>}</Button></Tip>}
      {all && <Menu items={past} trigger={<Button size="sm" variant="ghost" pressed={overHistory} aria-label={overHistory ? 'History: the kept candles are shown' : 'History'}><Icon icon={History} size="sm" />{words && (overHistory ? 'Kept history' : 'History')}</Button>} />}
      <span className="mkr__gap" />
      {all && <Menu align="end" items={[{ kind: 'label', label: 'Charts in this window' }, ...splits]} trigger={<Button size="sm" variant="ghost" iconOnly pressed={split !== 'one'} aria-label={`How many charts: ${SPLITS[split].label}`}><Icon icon={SPLIT_ICON[split]} size="sm" /></Button>} />}
      <Menu align="end" items={more} trigger={<Button size="sm" variant="ghost" iconOnly aria-label="More for the chart"><Icon icon={Ellipsis} size="sm" /></Button>} />
    </div>
  )
}
