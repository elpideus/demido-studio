/* The symbol search: a symbol by its name, as you type; the star puts it in the watchlist. Typing on the chart comes
   here too, as in TradingView. */
import { useEffect, useRef, useState, type RefObject } from 'react'
import { Search, Star } from 'lucide-react'
import { coreGet } from '@/data/core'
import { Button, Glyph, Icon, Tip, useOwnDocument } from '@/ui'
import { isSend } from '@/ui/keys'
import { KIND, type Symbol } from './kept'
import type { Market } from './market'

/** How long typing rests before Tiingo is asked: its free plan counts each search. */
const REST_MS = 450

/** The person's symbols that fit what is typed: those that begin with it first. */
export function matching(symbols: Symbol[], text: string): Symbol[] {
  const needle = text.trim().toLowerCase()
  if (!needle) return symbols
  const rank = (s: Symbol) => (s.id.toLowerCase().startsWith(needle) ? 0 : s.name.toLowerCase().startsWith(needle) ? 1 : 2)
  return symbols.filter((s) => `${s.id} ${s.id.replace('/', '')} ${s.name} ${s.kind}`.toLowerCase().includes(needle)).sort((a, b) => rank(a) - rank(b))
}

/** A letter typed on the chart, and when: the same one can be typed again. */
export interface Typed { text: string; at: number }

export function FindSymbol({ m, box, typed, onStocks }: { m: Market; box: RefObject<HTMLInputElement | null>; typed: Typed | null; onStocks: () => void }) {
  const { symbols, watch, stocks } = m
  const [q, setQ] = useState('')
  const [open, setOpen] = useState(false)
  const [at, setAt] = useState(0)
  const [found, setFound] = useState<Symbol[]>([])
  const [finding, setFinding] = useState(false)
  const [failed, setFailed] = useState<string | null>(null)
  const whole = useRef<HTMLDivElement>(null)
  const list = useRef<HTMLUListElement>(null)
  const doc = useOwnDocument()
  const needle = q.trim().toLowerCase()
  // Stocks and ETFs from Tiingo's search (M22).
  useEffect(() => {
    setFailed(null)
    if (!stocks?.key || needle.length < 2) { setFound([]); return }
    let alive = true
    setFinding(true)
    const timer = window.setTimeout(() => {
      void coreGet<Symbol[]>(`/markets/search?q=${encodeURIComponent(needle)}`).then((all) => { if (alive) setFound(all.filter((s) => s.kind === 'stock')) }, (e: Error) => { if (alive) { setFound([]); setFailed(e.message) } }).finally(() => { if (alive) setFinding(false) })
    }, REST_MS)
    return () => { alive = false; window.clearTimeout(timer); setFinding(false) }
  }, [needle, stocks?.key?.ends_with])
  useEffect(() => { if (typed) { setQ(typed.text); setAt(0); setOpen(true); box.current?.focus() } }, [typed?.at])
  const own = matching(symbols, q)
  const hits = [...own, ...found.filter((f) => !own.some((o) => o.id === f.id))].slice(0, 40)
  useEffect(() => {
    if (!open) return
    const away = (e: Event) => { if (!whole.current?.contains(e.target as Node)) setOpen(false) }
    doc.addEventListener('pointerdown', away)
    return () => doc.removeEventListener('pointerdown', away)
  }, [doc, open])
  useEffect(() => { list.current?.querySelector('[data-at]')?.scrollIntoView?.({ block: 'nearest' }) }, [at])
  const toChart = () => box.current?.closest('.scr')?.querySelector<HTMLElement>('.mk__box')?.focus()
  const go = (s: Symbol) => { m.remember(s); m.setSymbol(s.id); setQ(''); setOpen(false); toChart() }
  const star = (s: Symbol) => { m.remember(s); m.star(s.id) }
  return (
    <div className="mkr__find" ref={whole} onBlur={(e) => { if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget as Node)) setOpen(false) }}>
      <label className="d-input-wrap">
        <Icon icon={Search} />
        <input ref={box} className="d-input" type="search" placeholder="Find a symbol" aria-label="Find a symbol" role="combobox" aria-expanded={open} aria-controls="mkr-hits" aria-autocomplete="list" aria-activedescendant={open && hits[at] ? `mkr-hit-${at}` : undefined} autoComplete="off" spellCheck={false} value={q}
          onFocus={() => setOpen(true)} onClick={() => setOpen(true)} onChange={(e) => { setQ(e.target.value); setAt(0); setOpen(true) }}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') { e.preventDefault(); setOpen(true); setAt((a) => Math.min(hits.length - 1, a + 1)) }
            else if (e.key === 'ArrowUp') { e.preventDefault(); setAt((a) => Math.max(0, a - 1)) }
            else if (isSend(e)) { e.preventDefault(); if (hits[at]) go(hits[at]) }
            else if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); if (q) setQ(''); else if (open) setOpen(false); else toChart() }
          }} />
      </label>
      {open && (
        <ul ref={list} tabIndex={-1} className="d-menu app-pop mkr__hits" id="mkr-hits" role="listbox" aria-label="Symbols">
          {hits.map((s, i) => (
            <li key={s.id} id={`mkr-hit-${i}`} role="option" aria-selected={i === at} className="mkr__hit" data-at={i === at ? '' : undefined} onPointerEnter={() => setAt(i)}>
              <button type="button" tabIndex={-1} className="mkr__hit-name" onClick={() => go(s)}>
                <span className="d-mono">{s.id}</span><span className="mkr__hit-what">{s.name}</span>
                <span className="d-badge d-badge--outline">{KIND[s.kind] ?? s.kind}</span>
              </button>
              <Tip label={watch.includes(s.id) ? 'Take it off the watchlist' : 'Add it to the watchlist'}>
                <Button size="sm" variant="ghost" iconOnly tabIndex={-1} pressed={watch.includes(s.id)} aria-label={`Watch ${s.id}`} onClick={() => star(s)}><Icon icon={Star} size="sm" /></Button>
              </Tip>
            </li>
          ))}
          {finding && <li className="mkr__none"><Glyph name="task-running" busy /> Asking Tiingo for stocks…</li>}
          {failed && <li className="mkr__none">Tiingo was not asked. {failed}</li>}
          {!hits.length && !finding && !failed && <li className="mkr__none">No symbol matches “{q.trim()}”{stocks?.key ? ', here or at Tiingo' : ''}.</li>}
          {stocks && !stocks.key && <li className="mkr__none"><button type="button" className="d-button d-button--sm d-button--ghost" onClick={() => { setOpen(false); onStocks() }}>Stocks and ETFs: add your Tiingo token…</button></li>}
          {stocks?.key && !needle && <li className="mkr__none">Stocks come from Tiingo: {stocks.asked_this_hour} of its {stocks.per_hour} requests this hour used.</li>}
        </ul>
      )}
    </div>
  )
}
