/* The Pine editor, under the chart: the script, run it, keep it, or have a model write it. It stays while the tester is in
   front, so that what is on the chart runs again on each new candle, symbol or timeframe. "Write with Demido" has a
   session's model write one, run it, and mend it from the engine's error. */
import { lazy, Suspense, useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { ChevronDown, Copy, FilePlus2, FlaskConical, FolderOpen, MessageSquareText, Play, Save, Sparkles, Trash2 } from 'lucide-react'
import { coreSend } from '@/data/core'
import { readNow, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { About, Button, Dialog, Glyph, Icon, Menu, Signal, Tip } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { shortTime } from '@/ui/format'
import { isSend } from '@/ui/keys'
import { useRoom } from '@/ui/room'
import { runScript, useEvery } from './indicators'
import { percent, type Script } from './kept'
import type { Market } from './market'
import { FIRST_SCRIPT, type PineError, type Ran, type Written } from './pine-run'

const PineCode = lazy(() => import('./pine-code'))
const NO_SCRIPTS: Script[] = []
const titleIn = (source: string) => source.match(/(?:indicator|strategy)\(\s*(?:title\s*=\s*)?["']([^"']+)/)?.[1] ?? 'Script'

export function Pine({ m, hidden, acts }: { m: Market; hidden: boolean; acts: React.ReactNode }) {
  const { symbol, interval, overHistory: whole, here, source, setSource, script: kept, setScript: setKept, runAsk, offAsk } = m
  /** Changes with each new candle: what is on the chart runs again. The candle being made changes several times a second,
      so not with each price. */
  const since = m.series.past.candles[0]?.t, all = m.series.all, newest = all[all.length - 1]
  const stamp = useEvery(`${since}:${newest?.t}:${newest?.c}`, all.length > 2000 ? 15_000 : 3_000)
  const navigate = useNavigate()
  const [error, setError] = useState<PineError | string | null>(null)
  const [got, setGot] = useState<{ at: string; ran: Ran | null } | null>(null)
  const ran = got?.at === here ? got.ran : null
  const { data: scripts = NO_SCRIPTS } = useRead<Script[]>('/markets/scripts')
  const [deleting, setDeleting] = useState<Script | null>(null)
  const [request, setRequest] = useState('')
  const [busy, setBusy] = useState(false)
  const [writing, setWriting] = useState(false)
  const [written, setWritten] = useState<Written | null>(null)
  const [bar, { w }] = useRoom<HTMLDivElement>()
  const words = w >= 46
  // The script that is on the chart, run again as the candles change; not the one being edited since.
  const onChart = useRef<string | null>(null)
  /** Counts the runs: only the last one asked for is put on the chart. */
  const runs = useRef(0)
  const run = async (src = source) => {
    const mine = ++runs.current
    setBusy(true)
    try {
      const r = await runScript(src, symbol, interval, { history: whole, since: whole ? undefined : since })
      if (runs.current !== mine) return
      setGot({ at: here, ran: r.ran })
      setError(r.error)
      onChart.current = r.ran ? src : null
      m.setEditor(r.ran ? { at: here, on: { key: 'editor', name: r.ran.title, ran: r.ran, times: r.times } } : null)
    } catch (e) { if (runs.current === mine) setError((e as Error).message) } finally { if (runs.current === mine) setBusy(false) }
  }
  const runNow = useRef(run)
  runNow.current = run
  /** The screen as it is now, for an answer that comes later. */
  const live = useRef(m)
  live.current = m
  // Made when it is first opened, and there from then on: what was typed can still be taken back.
  const seen = useRef(false)
  if (!hidden) seen.current = true
  useEffect(() => { if (onChart.current) void run(onChart.current) }, [symbol, interval, whole, stamp])
  // The window asks for the editor's script to run: an example was put in it.
  useEffect(() => { if (runAsk) void run() }, [runAsk])
  const off = () => { runs.current++; setBusy(false); setGot(null); setError(null); onChart.current = null; m.setEditor(null) }
  // It was taken off the chart from the chart itself.
  useEffect(() => { if (offAsk) off() }, [offAsk])

  /** Keeps what is in the editor: in place of the script it is of, or as a new one (`null`). */
  const keep = async (as: string | null = kept?.id ?? null) => {
    try {
      const k = await coreSend<Script>('PUT', '/markets/scripts', { id: as, name: titleIn(source), source })
      // Another one was opened meanwhile: the text is of that one now.
      setKept((now) => (now?.id === kept?.id ? k : now))
      await readNow('/markets/scripts')
      toast(`Kept on this computer: ${k.name}.`, undefined, 'task-done')
    } catch (e) { toast(`Not kept. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const openScript = (s: Script) => { m.replaceSource(s.source, `Opened ${s.name}.`, s); void run(s.source) }
  const forget = async (s: Script) => {
    setDeleting(null)
    try { await coreSend('DELETE', `/markets/scripts/${s.id}`); if (kept?.id === s.id) setKept(null); await readNow('/markets/scripts'); toast(`Deleted ${s.name}. Its text stays in the editor.`) } catch (e) { toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const write = async () => {
    if (!request.trim() || writing) return
    setWriting(true); setWritten(null)
    try {
      const w = await coreSend<Written>('POST', '/markets/pine/write', { request, symbol, interval, source, session: written?.session })
      setWritten(w)
      const put = () => {
        live.current.replaceSource(w.source, 'Demido’s script is in the editor.')
        setError(w.error)
        if (w.ran) void runNow.current(w.source)
      }
      // Typed in meanwhile: the person's script stays, and the model's is had by asking.
      if (live.current.source !== source) toast('You changed the script while Demido was writing, so yours was left as it is.', { label: 'Use what it wrote', run: put })
      else put()
    } catch (e) { toast(`Not written. ${(e as Error).message}`, undefined, 'task-failed') }
    setWriting(false)
  }
  const test = ran?.strategy
  const changed = Boolean(kept && kept.source !== source)
  return (
    <section className="mkr__pine" aria-label="Pine editor" hidden={hidden}>
      <div className="mkr__dock-bar" ref={bar}>
        <Menu trigger={<Button size="sm" variant="ghost" aria-label={`Script: ${titleIn(source)}`}><span className="mkr__script" dir="auto">{titleIn(source)}</span>{changed && <span className="mkr__dot" title="Changed since it was kept" />}<Icon icon={ChevronDown} size="sm" /></Button>} items={[
          { label: 'New script', lead: <Icon icon={FilePlus2} size="sm" />, onSelect: () => m.replaceSource(FIRST_SCRIPT, 'A new script is in the editor.', null) },
          ...(kept ? [{ label: 'Keep as a copy', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void keep(null) } as const, { label: 'Delete…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(kept) } as const] : []),
          ...(scripts.length ? [{ kind: 'sep' } as const, { kind: 'label', label: 'Kept on this computer' } as const, ...scripts.map((s) => ({ label: s.name, lead: <Icon icon={FolderOpen} size="sm" />, checked: s.id === kept?.id, hint: shortTime(s.updated_at), onSelect: () => openScript(s) }))] : []),
        ]} />
        <Tip label={<>Run on the chart <kbd className="d-kbd">Ctrl+Enter</kbd></>}><Button size="sm" variant="primary" aria-label="Run on the chart" disabled={busy} onClick={() => void run()}><Icon icon={Play} size="sm" />{words ? 'Run on the chart' : 'Run'}</Button></Tip>
        <Button size="sm" variant="ghost" iconOnly={!words} aria-label="Keep" onClick={() => void keep()}><Icon icon={Save} size="sm" />{words && 'Keep'}</Button>
        {ran && <Button size="sm" variant="ghost" onClick={off}>{words ? 'Take off the chart' : 'Take off'}</Button>}
        <span className="mkr__gap" />
        <Tip label="Copies the script, to paste into TradingView yourself"><Button size="sm" variant="ghost" iconOnly aria-label="Copy for TradingView" onClick={() => void copyText(source, 'The script is on the clipboard.')}><Icon icon={Copy} size="sm" /></Button></Tip>
        <About label="About the Pine editor" side="top"><p>Demido’s own engine reads a part of the Pine language: indicators, and strategies with if blocks. A script can behave differently in TradingView, which owns the name Pine Script and has nothing to do with Demido.</p></About>
        {acts}
      </div>
      <div className="mkr__write">
        {seen.current && <Suspense fallback={<p className="mkr__none">Opening the editor…</p>}><PineCode text={source} onText={setSource} onRun={(t) => void run(t)} wrong={error && typeof error !== 'string' ? error.line : 0} /></Suspense>}
        <div className="mkr__beside">
          {error && <Signal level="caution">{typeof error === 'string' ? error : `Line ${error.line}, column ${error.col}: ${error.message}`}</Signal>}
          {ran && !error && !test && <p className="mkr__said">On the chart: {ran.plots.length} {ran.plots.length === 1 ? 'line' : 'lines'}{ran.overlay ? ', over the candles' : ', in a pane of its own'}.</p>}
          {ran && !error && test && (
            <div className="mkr__sum">
              <p className="mkr__said">{test.figures.closed_trades} closed {test.figures.closed_trades === 1 ? 'trade' : 'trades'}, net <span className="d-mono" data-sign={test.figures.net_profit > 0 ? 'up' : test.figures.net_profit < 0 ? 'down' : undefined}>{percent(test.figures.net_profit_pct)}</span>{test.figures.percent_profitable != null ? `, ${test.figures.percent_profitable.toFixed(1)}% profitable` : ''}.</p>
              <Button size="sm" onClick={() => m.setDock('tester')}><Icon icon={FlaskConical} size="sm" />Open the strategy tester</Button>
            </div>
          )}
          <label className="d-field">
            <span className="d-field__label">Ask Demido to write or change it</span>
            <textarea className="d-input" rows={3} placeholder="Buy when the RSI crosses above 30, sell above 70" value={request} onChange={(e) => setRequest(e.target.value)}
              onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); void write() } }} />
          </label>
          <span className="mkr__acts">
            <Button size="sm" disabled={writing || !request.trim()} onClick={() => void write()}>{writing ? <Glyph name="task-running" busy /> : <Icon icon={Sparkles} size="sm" />}{writing ? 'Writing…' : 'Write with Demido'}</Button>
            {written && <Button size="sm" variant="ghost" onClick={() => navigate(`/sessions/${encodeURIComponent(written.session)}`)}><Icon icon={MessageSquareText} size="sm" />{written.tries} {written.tries === 1 ? 'try' : 'tries'}, in its session</Button>}
          </span>
          {written && written.mended.length > 0 && <p className="mkr__said">Mended by Demido so that it runs: {written.mended.join('; ')}.</p>}
        </div>
      </div>
      {deleting && (
        <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={`Delete “${deleting.name}”?`} text="It is deleted from this computer. What is in the editor stays there."
          actions={<><Button onClick={() => setDeleting(null)}>Cancel</Button><Button variant="danger" onClick={() => void forget(deleting)}>Delete</Button></>} />
      )}
    </section>
  )
}
