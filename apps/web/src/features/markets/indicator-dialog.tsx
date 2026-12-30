/* Finding an indicator to put on the charts, and what one is set to (M37). */
import { useEffect, useState } from 'react'
import { Activity, ChartColumn, ChartSpline, Check, Code, Gauge, UserRound, type LucideIcon } from 'lucide-react'
import { Button, Dialog, Icon, Select, Switch } from '@/ui'
import { Group, List, Row } from '@/ui/list'
import { changedFrom, scriptOf, useRan, useWrong } from './indicators'
import type { BuiltIn, Inputs, Script } from './kept'
import type { Market } from './market'
import type { Input } from './pine-run'

const KINDS: { id: string; label: string; icon: LucideIcon }[] = [{ id: 'trend', label: 'Trend', icon: ChartSpline }, { id: 'momentum', label: 'Momentum', icon: Gauge }, { id: 'spread', label: 'How far prices spread', icon: Activity }, { id: 'volume', label: 'Volume', icon: ChartColumn }]
const isStrategy = (s: Script) => /\bstrategy\s*\(/.test(s.source)

export function IndicatorDialog({ m, onClose, onSet, onWrite }: { m: Market; onClose: () => void; onSet: (key: string) => void; onWrite: () => void }) {
  const [q, setQ] = useState('')
  const needle = q.trim().toLowerCase()
  const fits = (...words: (string | undefined)[]) => !needle || words.join(' ').toLowerCase().includes(needle)
  const on = (of: string) => m.indicators.filter((i) => i.of === of).length
  const found = KINDS.map((k) => ({ ...k, all: m.builtIn.filter((b) => (b.kind ?? 'trend') === k.id && fits(b.name, b.about, k.label)) })).filter((k) => k.all.length)
  const own = m.scripts.filter((s) => fits(s.name, 'yours script'))
  const first = found[0]?.all[0]
  const row = (of: string, name: string, about: string | undefined, icon: LucideIcon, press: () => void) => {
    const n = on(of)
    return (
      <Row key={of} opens={false} name={name} lead={<Icon icon={icon} />} title={name} sub={about} end={n ? <span className="mki__on"><Icon icon={Check} size="sm" />{n > 1 ? `${n} on the chart` : 'on the chart'}</span> : undefined} onSelect={press}
        menu={n ? [
          { label: 'Put another one on the chart', onSelect: press },
          ...m.indicators.filter((i) => i.of === of).flatMap((i, k) => [{ label: n > 1 ? `Set number ${k + 1}…` : 'Set it…', onSelect: () => onSet(i.key) }, { label: n > 1 ? `Take number ${k + 1} off` : 'Take it off the chart', onSelect: () => m.remove(i.key) }]),
        ] : undefined} />
    )
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Indicators" text="Worked out on this computer by Demido’s own engine. Press one to put it on the chart; the same one can be there several times, each set in its own way."
      actions={<><Button onClick={onWrite}><Icon icon={Code} size="sm" />Write or paste a script</Button><Button variant="primary" onClick={onClose}>Done</Button></>}>
      <div className="mki">
        <input className="d-input" type="search" autoFocus placeholder="Find an indicator" aria-label="Find an indicator" value={q} onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing && needle && (first || own[0])) { e.preventDefault(); m.add(first ? first.id : `own:${own[0]!.id}`); setQ('') } else if (e.key === 'Escape' && q) { e.preventDefault(); e.stopPropagation(); setQ('') } }} />
        <div className="mki__list">
          <List label="Indicators">
            {own.length > 0 && <Group label="Yours">{own.map((s) => row(`own:${s.id}`, s.name, isStrategy(s) ? 'A strategy: opens in the editor, and is tested' : 'A script you kept', UserRound, () => { if (isStrategy(s)) { m.replaceSource(s.source, `Opened ${s.name}.`, s); m.setRunAsk((n) => n + 1); m.setDock('pine'); onClose() } else m.add(`own:${s.id}`) }))}</Group>}
            {found.map((k) => <Group key={k.id} label={k.label}>{k.all.map((b: BuiltIn) => row(b.id, b.name, b.about, k.icon, () => m.add(b.id)))}</Group>)}
          </List>
          {!found.length && !own.length && <p className="mkr__none">No indicator matches “{q.trim()}”. You can have Demido write one in the Pine editor.</p>}
        </div>
      </div>
    </Dialog>
  )
}

const SOURCES: Record<string, string> = { open: 'Open', high: 'High', low: 'Low', close: 'Close', hl2: 'Middle of high and low', hlc3: 'Mean of high, low and close', ohlc4: 'Mean of all four', volume: 'Volume' }

/** A field for each thing a script lets one set. */
export function InputFields({ inputs, given, onChange }: { inputs: Input[]; given: Inputs; onChange: (to: Inputs) => void }) {
  return <div className="mki__inputs">{inputs.map((i) => <InputField key={i.name} i={i} value={given[i.name] ?? i.default} onChange={(v) => onChange({ ...given, [i.name]: v })} />)}</div>
}
function InputField({ i, value, onChange }: { i: Input; value: string | number | boolean; onChange: (v: string | number | boolean) => void }) {
  const [typed, setTyped] = useState<string | null>(null)
  // What is set from elsewhere (back to how it comes) is written over what was typed.
  useEffect(() => { if (typed !== null && Number(typed.replace(',', '.')) !== value) setTyped(null) }, [value])
  if (i.kind === 'bool') return <div className="mkr__switch"><Switch checked={Boolean(value)} onChange={onChange} label={i.name} /><span>{i.name}</span></div>
  const options = i.options.length ? i.options.map((o) => ({ value: String(o), label: String(o) })) : i.kind === 'source' ? Object.entries(SOURCES).map(([v, label]) => ({ value: v, label })) : null
  const numeric = i.kind === 'int' || i.kind === 'float'
  if (options) return <div className="d-field"><span className="d-field__label">{i.name}</span><Select label={i.name} value={String(value)} onChange={(v) => onChange(numeric ? Number(v) : v)} options={options} /></div>
  if (i.kind === 'colour') return <label className="d-field"><span className="d-field__label">{i.name}</span><input className="d-colorwell" type="color" value={String(value).slice(0, 7)} onChange={(e) => onChange(e.target.value)} /></label>
  if (!numeric) return <label className="d-field"><span className="d-field__label">{i.name}</span><input className="d-input" value={String(value)} maxLength={200} onChange={(e) => onChange(e.target.value)} /></label>
  const text = typed ?? String(value), n = Number(text.replace(',', '.'))
  const wrong = text.trim() === '' || !Number.isFinite(n) || i.kind === 'int' && !Number.isInteger(n) || i.min !== null && n < i.min || i.max !== null && n > i.max
  return (
    <label className="d-field">
      <span className="d-field__label">{i.name}</span>
      <input className="d-input d-input--mono" type="text" inputMode="decimal" value={text} aria-invalid={wrong} onChange={(e) => {
        setTyped(e.target.value)
        const v = Number(e.target.value.replace(',', '.'))
        if (e.target.value.trim() && Number.isFinite(v) && (i.kind !== 'int' || Number.isInteger(v)) && (i.min === null || v >= i.min) && (i.max === null || v <= i.max)) onChange(v)
      }} onKeyDown={(e) => {
        if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown' || wrong) return
        e.preventDefault()
        const step = i.step ?? (i.kind === 'int' ? 1 : 0.1), to = Number((n + (e.key === 'ArrowUp' ? step : -step)).toFixed(8))
        if ((i.min === null || to >= i.min) && (i.max === null || to <= i.max)) { setTyped(null); onChange(to) }
      }} />
      {wrong && <span className="d-field__help">{i.min !== null && i.max !== null ? `From ${i.min} to ${i.max}${i.kind === 'int' ? ', a whole number' : ''}.` : i.kind === 'int' ? 'A whole number.' : 'A number.'}</span>}
    </label>
  )
}

/** What one on the chart is set to: it is drawn anew as it is changed. */
export function IndicatorSettings({ m, which, onClose }: { m: Market; which: string; onClose: () => void }) {
  const i = m.indicators.find((x) => x.key === which), script = i && scriptOf(i.of, m.builtIn, m.scripts)
  const ran = useRan(m.here, which), wrong = useWrong(m.here, which)
  const [was] = useState(i?.inputs)
  if (!i || !script) return null
  const inputs = ran?.inputs ?? [], given = i.inputs ?? {}
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={script.name} text={'about' in script ? (script as BuiltIn).about : undefined}
      actions={<>{i.inputs && <Button onClick={() => m.setInputs(which, undefined)}>As it comes</Button>}<Button onClick={() => { m.setInputs(which, was); onClose() }}>Cancel</Button><Button variant="primary" onClick={onClose}>Done</Button></>}>
      {wrong && <p className="mkr__none">{wrong}</p>}
      {ran && !inputs.length && <p className="mkr__none">Nothing about it can be set.</p>}
      <InputFields inputs={inputs} given={given} onChange={(to) => m.setInputs(which, ran ? changedFrom(to, ran) : to)} />
    </Dialog>
  )
}
