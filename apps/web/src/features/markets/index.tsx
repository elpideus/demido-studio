/* Markets (DECISIONS M2, M3, M7, M9, M15 to M20; research note 33), laid out as TradingView lays a chart out (M20): the
   symbol and what the chart shows along the top, the drawing tools down the left, the chart in the middle, the watchlist,
   the symbol in figures and the alerts at the right, and under the chart the Pine editor and the strategy tester.

   Prices from public feeds through the core (Kraken, Coinbase when Kraken does not answer, the ECB's daily rates), and
   stocks from Tiingo with the person's own token (M21 to M23), drawn by Demido's own chart. Every indicator is a script of
   Demido's own Pine-compatible engine, run by the core, the built-in ones too. Nothing here places an order, and nothing
   reads TradingView.

   market.ts is what it knows and does; chart, toolbar, tools, watch, dock, pine and tester are its parts. */
import { useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { Bell, ChartCandlestick, CirclePlus, Copy, History, Maximize2, MessagesSquare, Minimize2, Minus, RotateCcw, Star, StarOff, X } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { showSettings } from '@/app/settings-at'
import { toast } from '@/data/toasts'
import { useInFront } from '@/data/about'
import { AskBeside } from '@/features/sessions/ask-beside'
import { Button, Empty, Icon, Signal, Skeleton, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { Main, Screen, useScreen } from '@/ui/screen'
import { AlertDialog } from './alerts'
import { Chart } from './chart'
import { CANDLE_OPTIONS, CandleColours } from './colours'
import { CompareDialog } from './compare'
import { DockPlace, Foot } from './dock'
import { HistoryDialog } from './history'
import { day, fmt, labelOf } from './kept'
import { Keys, KeysDialog } from './keys'
import { LayoutMenu } from './layouts'
import { useMarket, type Market } from './market'
import { pictureOf, save } from './picture'
import { Pine } from './pine'
import { StocksKey } from './stocks'
import { Tester } from './tester'
import { Toolbar } from './toolbar'
import { Tools } from './tools'
import { Moved, Watching, type AlertAsk } from './watch'
import './markets.css'

const APP = { icon: ChartCandlestick, title: 'Markets' }
type Open = 'stocks' | 'history' | 'compare' | 'keys' | null

export function Markets() {
  const m = useMarket()
  const go = useNavigate()
  const find = useRef<HTMLInputElement>(null)
  const keyboard = useRef(false)
  const [open, setOpen] = useState<Open>(null)
  const [alert, setAlert] = useState<AlertAsk | null>(null)
  const [asking, setAsking] = useState(false)
  const [follows, setFollows] = useState(true)
  const [tall, setTall] = useState(false)
  /** Typed on the chart: the search goes on from it. */
  const [typed, setTyped] = useState<{ text: string; at: number } | null>(null)
  const { symbol, sym, last, candles } = m
  const newAlert = (price: number) => setAlert({ symbol, price })
  const picture = async () => {
    const svg = m.chart.current?.svg()
    if (!svg) return
    try { save(await pictureOf(svg, `${symbol} · ${m.tf.label} · ${day(Date.now())}`), `${symbol.replace('/', '-')}_${labelOf(m.interval)}.png`) } catch (e) { toast(`No picture was made. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const watched = m.watch.includes(symbol)
  const ofSymbol: MenuEntry[] = [
    { label: watched ? 'Take off the watchlist' : 'Add to the watchlist', lead: <Icon icon={watched ? StarOff : Star} size="sm" />, onSelect: () => { if (sym) m.remember(sym); m.star(symbol) } },
    { label: 'Alert on it…', lead: <Icon icon={Bell} size="sm" />, disabled: !last, onSelect: () => last && newAlert(last.c) },
    { label: 'Compare…', lead: <Icon icon={CirclePlus} size="sm" />, onSelect: () => setOpen('compare') },
    { label: 'History…', lead: <Icon icon={History} size="sm" />, onSelect: () => setOpen('history') },
  ]
  const onChart = (price: number): MenuEntry[] => [
    { label: `Alert at ${fmt(price)}…`, lead: <Icon icon={Bell} size="sm" />, onSelect: () => newAlert(price) },
    { label: `Horizontal line at ${fmt(price)}`, lead: <Icon icon={Minus} size="sm" />, onSelect: () => { const at = { i: candles.length - 1, p: price }; m.draw([...m.placed, { id: Date.now(), type: 'hline', a: at, b: at }]) } },
    { label: 'Copy the price', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(String(Number(price.toPrecision(8))), `Copied ${fmt(price)}.`) },
    { kind: 'sep' },
    { label: 'Logarithmic prices', checked: m.log, onSelect: () => m.setLog(!m.log) },
    { label: 'Back to how it opened', lead: <Icon icon={RotateCcw} size="sm" />, onSelect: () => m.chart.current?.reset() },
  ]
  useInFront(last && { about: { kind: 'chart', symbol, interval: m.interval }, title: `${symbol}, ${m.tf.label}` })
  const dockActs = <>
    <Tip label={tall ? 'Show the chart again' : 'Over the whole chart'}><Button size="sm" variant="ghost" iconOnly pressed={tall} aria-label={tall ? 'Show the chart again' : 'Over the whole chart'} onClick={() => setTall(!tall)}><Icon icon={tall ? Minimize2 : Maximize2} size="sm" /></Button></Tip>
    <Tip label="Close"><Button size="sm" variant="ghost" iconOnly aria-label={m.dock === 'tester' ? 'Close the tester' : 'Close the editor'} onClick={() => { m.setDock(null); setTall(false) }}><Icon icon={X} size="sm" /></Button></Tip>
  </>

  return (
    <Screen name="markets" className="mkr" list={false} detailsTitle={asking ? 'Ask about this chart' : 'Prices and alerts'} details={
      <div className="mkr__panel" style={m.colours.vars}>
        {asking && last ? <AskBeside about={{ kind: 'chart', symbol, interval: m.interval }} title={`About ${symbol}, ${m.tf.label}`} suggestions={['What did it do over this range?', 'When were its highest and lowest, and what came before each?', 'Describe the last few candles.']} /> : <Watching m={m} onAlert={setAlert} />}
      </div>}>
      <Main app={APP} flush title={<span className="mkr__name">{symbol}</span>} menu={ofSymbol} sub={<Price m={m} />} actions={<Acts m={m} asking={asking} onAsk={setAsking} />}
        below={<Toolbar m={m} box={find} typed={typed} onStocks={() => setOpen('stocks')} onHistory={() => setOpen('history')} onCompare={() => setOpen('compare')} onPicture={() => void picture()} onKeys={() => setOpen('keys')} onColours={() => showSettings(go, 'markets.candles')} />}>
        <div className="mkr__body mk" data-dock={m.dock ? (tall ? 'tall' : 'open') : undefined} style={m.colours.vars}>
          <div className="mk__stage">
            <Tools m={m} />
            {candles.length > 0 ? (
              <Chart key={m.here} all={candles} times={m.times} tf={m.tf} type={m.type} hollow={m.colours.style === 'hollow'} log={m.log} shown={m.shown} marks={m.marks} compare={m.comparedLines} focus={m.focus}
                handle={m.chart} held={keyboard} since={m.span ? m.span.since : undefined} onMoved={() => m.span && m.setSpan(null)} onFollows={setFollows}
                tool={m.tool} onTool={m.setTool} drawings={m.placed} onDrawings={m.draw} hideDrawings={m.hideDrawings}
                alerts={m.alerts.filter((a) => a.symbol === symbol && a.state === 'on')} onAlert={newAlert} onAlertMove={(id, price) => void m.changeAlert(id, { price: Number(price.toPrecision(6)) })}
                onAlertPick={(id) => { const a = m.alerts.find((x) => x.id === id); if (a) setAlert({ symbol, price: a.price, alert: a }) }}
                title={`${symbol}, ${m.tf.label}`} onHide={m.hide} onRemove={m.remove} onUncompare={(id) => m.setCompare(m.compare.filter((x) => x !== id))} menu={onChart} onLetter={(text) => setTyped({ text, at: Date.now() })} />
            ) : (
              <div className="mkr__cover">
                {m.problem && !m.data ? <Signal level="caution" actions={<Button size="sm" disabled={m.asking} onClick={() => void m.readFresh()}>Try again</Button>}>The prices of {symbol} could not be read. {m.problem}</Signal>
                  : !m.data ? <Skeleton rows={5} /> : <Empty icon={ChartCandlestick} title="No candles" text="The feed has none for this timeframe. Choose another one above." />}
              </div>
            )}
          </div>
          <Foot m={m} follows={follows} onHistory={() => setOpen('history')} />
          <DockPlace open={m.dock !== null}>
            <Pine m={m} hidden={m.dock !== 'pine'} acts={dockActs} />
            <Tester m={m} hidden={m.dock !== 'tester'} acts={dockActs} onHistory={() => setOpen('history')} />
          </DockPlace>
        </div>
      </Main>
      <Keys m={m} find={find} />
      {open === 'stocks' && <StocksKey onClose={() => setOpen(null)} />}
      {open === 'history' && <HistoryDialog m={m} onClose={() => setOpen(null)} />}
      {open === 'compare' && <CompareDialog m={m} onClose={() => setOpen(null)} />}
      {open === 'keys' && <KeysDialog onClose={() => setOpen(null)} />}
      {alert && <AlertDialog ask={alert} onClose={() => setAlert(null)} onDone={m.readAlerts} />}
    </Screen>
  )
}

/** Beside the symbol: what it costs, how far it moved, and what it is. */
function Price({ m }: { m: Market }) {
  if (!m.last) return <>{m.sym?.name}</>
  return (
    <span className="mkr__now" style={m.colours.vars}>
      <span className="mkr__price">{fmt(m.last.c)}</span>
      <Moved by={m.moved} />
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
