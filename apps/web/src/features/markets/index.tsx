/* Markets (DECISIONS M2, M3, M7, M9, M15 to M20, M34 to M42), laid out as TradingView lays a chart out (M20): the symbol
   and what the charts show along the top, the drawing tools down the left, the charts in the middle, the watchlist, the
   symbol in figures and the alerts at the right, and under the charts the Pine editor and the strategy tester.

   Prices from public feeds through the core: Kraken and Coinbase, as they are traded; the central banks' daily rates;
   and stocks from Tiingo with the person's own token (M21 to M23); drawn by Demido's own chart. Every indicator is a
   script of Demido's own Pine-compatible engine, run by the core, the built-in ones too. Nothing here places an order,
   and nothing reads TradingView.

   market.ts is what it knows and does; series, live, lists and indicators read what is shown; cells, chart, toolbar, tools,
   watch, dock, pine and tester are its parts. */
import { useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { Bell, ChartCandlestick, CirclePlus, Copy, Eye, History, Maximize2, MessagesSquare, Minimize2, Minus, Rewind, RotateCcw, Ruler, Star, StarOff, X } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { showSettings } from '@/app/settings-at'
import { toast } from '@/data/toasts'
import { useInFront } from '@/data/about'
import { AskBeside } from '@/features/sessions/ask-beside'
import { Button, Icon, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { Main, Screen, useScreen } from '@/ui/screen'
import { AlertDialog, type AlertAsk } from './alerts'
import { Cells, type CellAsks } from './cells'
import { CANDLE_OPTIONS, CandleColours } from './colours'
import { CompareDialog } from './compare'
import { Moved } from './details'
import { DockPlace, Foot, GoTo } from './dock'
import { HistoryDialog } from './history'
import { IndicatorDialog, IndicatorSettings } from './indicator-dialog'
import { day, fmt, labelOf } from './kept'
import { Keys, KeysDialog, TimeframeDialog } from './keys'
import { LayoutMenu } from './layouts'
import { changeOf } from './lists'
import { useMarket, type Market } from './market'
import { pictureOf, save } from './picture'
import { Pine } from './pine'
import { ReplayBar } from './replay'
import { StocksKey } from './stocks'
import { Tester } from './tester'
import { lookItems, scaleItems, Toolbar } from './toolbar'
import { Tools } from './tools'
import { Watching } from './watch'
import { WordsDialog } from './words'
import './markets.css'

const APP = { icon: ChartCandlestick, title: 'Markets' }
type Open = 'stocks' | 'history' | 'compare' | 'keys' | 'date' | 'indicators' | { set: string } | { timeframe: string } | null

export function Markets() {
  const m = useMarket()
  const go = useNavigate()
  const find = useRef<HTMLInputElement>(null)
  const keyboard = useRef(false)
  const [open, setOpen] = useState<Open>(null)
  const [alert, setAlert] = useState<AlertAsk | null>(null)
  const [words, setWords] = useState<Parameters<CellAsks['onWords']>[0] | null>(null)
  const [asking, setAsking] = useState(false)
  const [follows, setFollows] = useState(true)
  const [tall, setTall] = useState(false)
  /** Typed on the chart: the search goes on from it. */
  const [typed, setTyped] = useState<{ text: string; at: number } | null>(null)
  const { symbol, sym, last, candles } = m
  const shut = () => setOpen(null)
  const newAlert = (price: number) => setAlert({ symbol, price })
  const picture = async () => {
    const svg = m.chart.current?.svg()
    if (!svg) return
    try { save(await pictureOf(svg, `${symbol} · ${m.tf.label} · ${day(Date.now())}`), `${symbol.replace(/[/:]/g, '-')}_${labelOf(m.interval)}.png`) } catch (e) { toast(`No picture was made. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const watched = m.watch.includes(symbol)
  const ofSymbol: MenuEntry[] = [
    { label: watched ? 'Take off the watchlist' : 'Add to the watchlist', lead: <Icon icon={watched ? StarOff : Star} size="sm" />, onSelect: () => { if (sym) m.remember(sym); m.star(symbol) } },
    { label: 'Alert on it…', lead: <Icon icon={Bell} size="sm" />, hint: 'Alt+A', disabled: !last, onSelect: () => last && newAlert(last.c) },
    { label: 'Compare…', lead: <Icon icon={CirclePlus} size="sm" />, onSelect: () => setOpen('compare') },
    { label: 'History…', lead: <Icon icon={History} size="sm" />, onSelect: () => setOpen('history') },
  ]
  const onChart = (price: number): MenuEntry[] => [
    { label: `Alert at ${fmt(price)}…`, lead: <Icon icon={Bell} size="sm" />, onSelect: () => newAlert(price) },
    { label: `Horizontal line at ${fmt(price)}`, lead: <Icon icon={Minus} size="sm" />, onSelect: () => { const at = { i: candles.length - 1, p: price }; m.putDrawing(symbol, { type: 'hline', a: at, b: at }, m.times, m.interval) } },
    { label: 'Copy the price', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(String(Number(price.toPrecision(8))), `Copied ${fmt(price)}.`) },
    { kind: 'sep' },
    { kind: 'more', label: 'The price axis says', lead: <Icon icon={Ruler} size="sm" />, items: scaleItems(m) },
    { kind: 'more', label: 'Shown on the chart', lead: <Icon icon={Eye} size="sm" />, items: lookItems(m) },
    { label: 'Look back as if it were then…', lead: <Icon icon={Rewind} size="sm" />, disabled: m.replay.at !== null, onSelect: () => m.setTool('replay') },
    { label: 'Back to how it opened', lead: <Icon icon={RotateCcw} size="sm" />, onSelect: () => m.chart.current?.reset() },
  ]
  useInFront(last && { about: { kind: 'chart', symbol, interval: m.interval }, title: `${symbol}, ${m.tf.label}` })
  const dockActs = <>
    <Tip label={tall ? 'Show the chart again' : 'Over the whole chart'}><Button size="sm" variant="ghost" iconOnly pressed={tall} aria-label={tall ? 'Show the chart again' : 'Over the whole chart'} onClick={() => setTall(!tall)}><Icon icon={tall ? Minimize2 : Maximize2} size="sm" /></Button></Tip>
    <Tip label="Close"><Button size="sm" variant="ghost" iconOnly aria-label={m.dock === 'tester' ? 'Close the tester' : 'Close the editor'} onClick={() => { m.setDock(null); setTall(false) }}><Icon icon={X} size="sm" /></Button></Tip>
  </>
  const asks: CellAsks = {
    keyboard, menu: onChart, onAlert: setAlert, onWords: setWords, onFollows: setFollows,
    onSet: (key) => (key === 'editor' ? m.setDock('pine') : setOpen({ set: key })),
    onType: (text) => (/\d/.test(text) ? setOpen({ timeframe: text }) : setTyped({ text, at: Date.now() })),
  }
  // The keys' own listener is made once: it is to do what is so now.
  const now = useRef({ last, newAlert })
  now.current = { last, newAlert }
  const keys = useMemo(() => ({ onDate: () => setOpen('date'), onAlert: () => { const { last, newAlert } = now.current; if (last) newAlert(last.c) } }), [])

  return (
    <Screen name="markets" className="mkr" list={false} detailsTitle={asking ? 'Ask about this chart' : 'Prices and alerts'} details={
      <div className="mkr__panel" style={m.colours.vars}>
        {asking && last ? <AskBeside about={{ kind: 'chart', symbol, interval: m.interval }} title={`About ${symbol}, ${m.tf.label}`} suggestions={['What did it do over this range?', 'When were its highest and lowest, and what came before each?', 'Describe the last few candles.']} /> : <Watching m={m} onAlert={setAlert} />}
      </div>}>
      <Main app={APP} flush title={<span className="mkr__name">{symbol}</span>} menu={ofSymbol} sub={<Price m={m} />} actions={<Acts m={m} asking={asking} onAsk={setAsking} />}
        below={<Toolbar m={m} box={find} typed={typed} onStocks={() => setOpen('stocks')} onHistory={() => setOpen('history')} onCompare={() => setOpen('compare')} onIndicators={() => setOpen('indicators')} onPicture={() => void picture()} onKeys={() => setOpen('keys')} onColours={() => showSettings(go, 'markets.candles')} />}>
        <div className="mkr__body mk" data-dock={m.dock ? (tall ? 'tall' : 'open') : undefined} style={m.colours.vars}>
          <div className="mk__stage">
            <Tools m={m} />
            <Cells m={m} asks={asks} />
            {m.tool === 'replay' && <p className="mkr__replay" role="status">Press the candle to look back from.<Button size="sm" variant="ghost" onClick={() => m.setTool('cursor')}>Cancel</Button></p>}
            <ReplayBar m={m} />
          </div>
          <Foot m={m} follows={follows} onDate={() => setOpen('date')} />
          <DockPlace open={m.dock !== null}>
            <Pine m={m} hidden={m.dock !== 'pine'} acts={dockActs} />
            <Tester m={m} hidden={m.dock !== 'tester'} acts={dockActs} onHistory={() => setOpen('history')} />
          </DockPlace>
        </div>
      </Main>
      <Keys m={m} find={find} {...keys} />
      {open === 'stocks' && <StocksKey onClose={shut} />}
      {open === 'history' && <HistoryDialog m={m} onClose={shut} />}
      {open === 'compare' && <CompareDialog m={m} onClose={shut} onStocks={() => setOpen('stocks')} />}
      {open === 'keys' && <KeysDialog onClose={shut} />}
      {open === 'date' && <GoTo m={m} onClose={shut} />}
      {open === 'indicators' && <IndicatorDialog m={m} onClose={shut} onSet={(key) => setOpen({ set: key })} onWrite={() => { shut(); m.setDock('pine') }} />}
      {open && typeof open === 'object' && 'set' in open && <IndicatorSettings m={m} which={open.set} onClose={shut} />}
      {open && typeof open === 'object' && 'timeframe' in open && <TimeframeDialog m={m} typed={open.timeframe} onTaken={() => { keyboard.current = true }} onClose={shut} />}
      {alert && <AlertDialog m={m} ask={alert} onClose={() => setAlert(null)} onDone={m.readAlerts} />}
      {words && <WordsDialog value={'drawing' in words ? words.drawing.text ?? '' : ''} onClose={() => setWords(null)} onDone={(text) => ('drawing' in words ? m.setDrawing(words.symbol, words.drawing.id, { text }) : m.putDrawing(words.symbol, { type: 'text', a: words.at, b: words.at, text }, words.times, words.interval))} />}
    </Screen>
  )
}

/** Beside the symbol: what it costs, how far it moved, and what it is. */
function Price({ m }: { m: Market }) {
  if (!m.last) return <>{m.sym?.name}</>
  const q = m.quotes[m.symbol], today = m.replay.at === null && q?.was ? changeOf(q) : null
  return (
    <span className="mkr__now" style={m.colours.vars}>
      <span className="mkr__price">{fmt(m.last.c)}</span>
      <span title={today ? 'Since the last day’s close' : 'Since the candle before'}><Moved by={today ?? m.moved} /></span>
      {m.data && m.problem && <Tip label={`These are the last prices that came. ${m.problem}`}><span className="d-badge d-badge--outline" tabIndex={0}>Not updated</span></Tip>}
      <span>{m.sym?.name}</span>
    </span>
  )
}

function Acts({ m, asking, onAsk }: { m: Market; asking: boolean; onAsk: (on: boolean) => void }) {
  const { size, details } = useScreen()
  const small = size === 'narrow'
  const on = asking && Boolean(details?.open)
  /** The panel was closed before it was asked in: it closes again after. */
  const opened = useRef(false)
  const press = () => {
    if (on) { onAsk(false); if (opened.current) details?.show(false); opened.current = false; return }
    onAsk(true)
    if (!details?.open) { opened.current = true; details?.show(true) }
  }
  return (
    <>
      <LayoutMenu layouts={m.layouts} small={small} />
      <Tip side="bottom" label="Ask about this chart, beside it"><Button size="sm" variant="ghost" iconOnly={small} pressed={on} disabled={!m.candles.length} aria-label="Ask Demido" onClick={press}><Icon icon={MessagesSquare} size="sm" />{!small && 'Ask Demido'}</Button></Tip>
    </>
  )
}

export const feature: Feature = {
  id: 'markets', title: 'Markets', icon: ChartCandlestick, group: 'connect', order: 3, path: 'markets', Page: Markets,
  settings: [
    {
      id: 'markets', title: 'Markets', order: 7,
      settings: [
        {
          id: 'markets.candles', type: 'select', label: 'Candle colours', default: 'classic', options: CANDLE_OPTIONS,
          desc: 'How rising and falling candles are drawn.',
          details: 'Default: green rises, red falls. "Hollow and solid" tells them apart by shape, for anyone who cannot tell red from green. "Custom" uses your own two colours.',
        },
        { id: 'markets.colours', type: 'custom', label: 'Custom candle colours', desc: 'Rising, then falling. Used when Candle colours is set to Custom.', Control: CandleColours },
      ],
    },
  ],
}
