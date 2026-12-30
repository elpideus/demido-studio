/* The symbol search (M34): a symbol by its name, as you type, of one kind or one exchange if asked; the star puts it in the
   watchlist. The person's own come first, then what the core finds in the exchanges' lists. Typing on the chart comes here
   too, as in TradingView. */
import { useEffect, useRef, useState, type RefObject } from 'react'
import { ChevronDown, Search, Star } from 'lucide-react'
import { coreGet } from '@/data/core'
import { Button, Glyph, Icon, Menu, Tip, useOwnDocument } from '@/ui'
import { count } from '@/ui/format'
import { isSend } from '@/ui/keys'
import { KIND, KINDS, type Found, type Symbol } from './kept'
import type { Market } from './market'

/** How long typing rests before the core is asked; longer when it asks Tiingo too, whose free plan counts each search. */
const REST_MS = 150
const REST_STOCKS_MS = 450
/** Shown at most: who sees more types more. */
const MOST = 60

export interface Only { kind: string | null; exchange: string | null }
const ANY: Only = { kind: null, exchange: null }

/** The person's symbols that fit what is typed: those that begin with it first. */
export function matching(symbols: Symbol[], text: string, only: Only = ANY): Symbol[] {
  const needle = text.trim().toLowerCase()
  const some = symbols.filter((s) => (!only.kind || s.kind === only.kind) && (!only.exchange || s.exchange === only.exchange))
  if (!needle) return some
  const rank = (s: Symbol) => (s.id.toLowerCase().startsWith(needle) ? 0 : s.name.toLowerCase().startsWith(needle) ? 1 : 2)
  return some.filter((s) => `${s.id} ${s.id.replace('/', '')} ${s.name} ${KIND[s.kind] ?? s.kind} ${s.exchange ?? ''}`.toLowerCase().includes(needle)).sort((a, b) => rank(a) - rank(b))
}

const NOTHING: Found = { symbols: [], total: 0, kinds: [], exchanges: [], problem: null }
/** The person's own that fit, then those of the exchanges. With nothing typed and nothing chosen, only their own. */
export function useFound(m: Market, text: string, only: Only) {
  const needle = text.trim(), asks = Boolean(needle || only.kind || only.exchange), stocks = Boolean(m.stocks?.key)
  const [got, setGot] = useState<{ of: string; found: Found; failed: string | null } | null>(null)
  const of = JSON.stringify([needle.toLowerCase(), only])
  useEffect(() => {
    if (!asks) return
    let alive = true
    const query = new URLSearchParams({ q: needle, limit: String(MOST), ...(only.kind ? { kind: only.kind } : null), ...(only.exchange ? { exchange: only.exchange } : null) })
    const timer = window.setTimeout(() => void coreGet<Found>(`/markets/search?${query.toString()}`).then((found) => { if (alive) setGot({ of, found, failed: null }) }, (e: Error) => { if (alive) setGot({ of, found: NOTHING, failed: e.message }) }), stocks ? REST_STOCKS_MS : REST_MS)
    return () => { alive = false; window.clearTimeout(timer) }
  }, [of, asks, stocks])
  const own = matching(m.symbols, text, only), mine = asks && got?.of === of ? got : null
  // While the next answer is on its way what is there stays, as far as it still fits.
  const theirs = asks && got ? (mine ? got.found.symbols : matching(got.found.symbols, text, only)) : []
  return {
    hits: [...own, ...theirs.filter((f) => !own.some((o) => o.id === f.id))].slice(0, MOST),
    finding: asks && !mine, failed: mine?.failed ?? null, problem: mine?.found.problem ?? null,
    more: mine ? Math.max(0, mine.found.total - mine.found.symbols.length) : 0,
    kinds: got?.found.kinds ?? NOTHING.kinds, exchanges: got?.found.exchanges ?? NOTHING.exchanges,
  }
}
export type Finding = ReturnType<typeof useFound>

/** Which kind, and which exchange. */
export function Filters({ m, only, onOnly, exchanges }: { m: Market; only: Only; onOnly: (o: Only) => void; exchanges: string[] }) {
  // What there is to choose from is known once something was found; until then, of the symbols at hand.
  const places = exchanges.length ? exchanges : [...new Set(m.symbols.map((s) => s.exchange).filter((x): x is string => Boolean(x)))]
  return (
    <div className="mkr__only" role="group" aria-label="Which symbols">
      {[null, ...Object.keys(KINDS)].map((k) => <button key={k ?? 'all'} type="button" className="mkr__span" aria-pressed={only.kind === k} onClick={() => onOnly({ ...only, kind: k })}>{k ? KINDS[k] : 'All'}</button>)}
      <Menu align="end" items={[{ kind: 'label', label: 'From' }, ...[null, ...places].map((x) => ({ label: x ?? 'Everywhere', checked: only.exchange === x, onSelect: () => onOnly({ ...only, exchange: x }) }))]}
        trigger={<button type="button" className="mkr__span mkr__from" aria-pressed={only.exchange !== null} aria-label={`From: ${only.exchange ?? 'everywhere'}`}>{only.exchange ?? 'Everywhere'}<Icon icon={ChevronDown} size="sm" /></button>} />
    </div>
  )
}

/** What stands under what was found: what is missing and why, and how to have stocks. */
export function FoundNotes({ m, found, text, onStocks }: { m: Market; found: Finding; text: string; onStocks: () => void }) {
  const { hits, finding, failed, problem, more } = found, { stocks } = m
  return (
    <>
      {finding && <p className="mkr__none"><Glyph name="task-running" busy /> Searching…</p>}
      {failed && <p className="mkr__none">The search did not work. {failed}</p>}
      {problem && <p className="mkr__none">{problem}</p>}
      {!hits.length && !finding && !failed && <p className="mkr__none">{text.trim() ? `No symbol matches “${text.trim()}”.` : 'There are none of these.'}</p>}
      {more > 0 && <p className="mkr__none">And {count(more)} more. Type more of the name to find them.</p>}
      {stocks && !stocks.key && <p className="mkr__none"><button type="button" className="d-button d-button--sm d-button--ghost" onClick={onStocks}>Stocks and ETFs: add your Tiingo token…</button></p>}
      {stocks?.key && !text.trim() && <p className="mkr__none">Stocks come from Tiingo: {stocks.asked_this_hour} of its {stocks.per_hour} requests this hour used.</p>}
    </>
  )
}

/** Something typed on the chart, and when: the same can be typed again. */
export interface Typed { text: string; at: number }

export function FindSymbol({ m, box, typed, onStocks }: { m: Market; box: RefObject<HTMLInputElement | null>; typed: Typed | null; onStocks: () => void }) {
  const { watch } = m
  const [q, setQ] = useState('')
  const [only, setOnly] = useState<Only>(ANY)
  const [open, setOpen] = useState(false)
  const [at, setAt] = useState(0)
  const whole = useRef<HTMLDivElement>(null)
  const list = useRef<HTMLUListElement>(null)
  const doc = useOwnDocument()
  const found = useFound(m, open ? q : '', open ? only : ANY), { hits } = found
  useEffect(() => { if (typed) { setQ(typed.text); setAt(0); setOpen(true); box.current?.focus() } }, [typed?.at])
  /** The menu of exchanges is drawn elsewhere on the page. */
  const inside = (el: EventTarget | null) => Boolean(whole.current?.contains(el as Node) || (el as Element | null)?.closest?.('.d-menu'))
  useEffect(() => {
    if (!open) return
    const away = (e: Event) => { if (!inside(e.target)) setOpen(false) }
    doc.addEventListener('pointerdown', away)
    return () => doc.removeEventListener('pointerdown', away)
  }, [doc, open])
  useEffect(() => { list.current?.querySelector('[data-at]')?.scrollIntoView?.({ block: 'nearest' }) }, [at])
  const toChart = () => box.current?.closest('.scr')?.querySelector<HTMLElement>('.mk__box')?.focus()
  const go = (s: Symbol) => { m.remember(s); m.setSymbol(s.id); setQ(''); setOnly(ANY); setOpen(false); toChart() }
  const star = (s: Symbol) => { m.remember(s); m.star(s.id) }
  return (
    <div className="mkr__find" ref={whole} onBlur={(e) => { if (e.relatedTarget && !inside(e.relatedTarget)) setOpen(false) }}>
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
        <div className="d-menu app-pop mkr__hits" onKeyDown={(e) => { if (e.key === 'Escape' && !e.defaultPrevented) { e.preventDefault(); box.current?.focus() } }}>
          <Filters m={m} only={only} exchanges={found.exchanges} onOnly={(o) => { setOnly(o); setAt(0); box.current?.focus() }} />
          <div className="mkr__scroll">
            <ul ref={list} tabIndex={-1} id="mkr-hits" role="listbox" aria-label="Symbols">
              {hits.map((s, i) => (
                <li key={s.id} id={`mkr-hit-${i}`} role="option" aria-selected={i === at} className="mkr__hit" data-at={i === at ? '' : undefined} onPointerEnter={() => setAt(i)}>
                  <button type="button" tabIndex={-1} className="mkr__hit-name" onClick={() => go(s)}>
                    <span className="d-mono">{s.id}</span><span className="mkr__hit-what">{s.name}</span>
                    {s.exchange && <span className="mkr__hit-from">{s.exchange}</span>}
                    <span className="d-badge d-badge--outline">{KIND[s.kind] ?? s.kind}</span>
                  </button>
                  <Tip label={watch.includes(s.id) ? 'Take it off the watchlist' : 'Add it to the watchlist'}>
                    <Button size="sm" variant="ghost" iconOnly tabIndex={-1} pressed={watch.includes(s.id)} aria-label={`Watch ${s.id}`} onClick={() => star(s)}><Icon icon={Star} size="sm" /></Button>
                  </Tip>
                </li>
              ))}
            </ul>
            <FoundNotes m={m} found={found} text={q} onStocks={() => { setOpen(false); onStocks() }} />
          </div>
        </div>
      )}
    </div>
  )
}
