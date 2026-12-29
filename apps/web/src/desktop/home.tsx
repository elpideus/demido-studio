/* The home screen (DECISIONS I28; the owner, 2026-12-29): on the desktop, over the wallpaper and under every window.
   The date, a place to ask, what waits for the person, what to go on with. A setting turns it off. */
import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { CalendarClock, MessageSquare, Search } from 'lucide-react'
import { useApps } from '@/data/apps'
import { ASKED, useNow } from '@/data/desk'
import { dropDraft, useDraft } from '@/data/drafts'
import { Glyph, Icon } from '@/ui'
import { shortTime } from '@/ui/format'
import { AskBox, NeedRow, useDeskEmpty } from './demido'
import { entries } from './entries'
import { grouped, type Row } from './found'
import { FoundRow, isAsked, showLauncher, useFound } from './launcher'
import { open } from './store'
import { useToneOnWallpaper } from './tone'

/** Today, told again when the day changes. */
function useToday() {
  const [day, setDay] = useState(() => new Date())
  useEffect(() => { const t = window.setInterval(() => setDay((d) => (new Date().toDateString() === d.toDateString() ? d : new Date())), 30_000); return () => window.clearInterval(t) }, [])
  return day.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' })
}

const NONE: never[] = []
/** The box to ask in, and what the words in it find by name, over the cards (DECISIONS I38). Enter asks Demido, as it
    does everywhere in this box; the arrow down goes into what was found. A question and a longer text find nothing. */
function AskOrFind() {
  const [text] = useDraft(ASKED, '')
  const [here, setHere] = useState(false)
  const at = useRef<HTMLDivElement>(null)
  const words = text.trim()
  const looks = here && words.length > 1 && !text.includes('\n') && !isAsked(words) ? words : ''
  const own = useApps((s) => s.list)
  const [apps, setApps] = useState(entries)
  useEffect(() => setApps(entries()), [own])
  const { rows } = useFound(looks, null, apps, NONE, { deep: false })
  const found = looks ? grouped(rows, null, null).flatMap((g) => g.rows).slice(0, 5) : []
  const go = (r: Row) => { dropDraft(ASKED); if (r.path) open(r.path, { state: { ...(r.state as object | undefined), asked: Date.now() } }) }
  const all = () => { showLauncher(true, words); dropDraft(ASKED) }
  const keys = (e: ReactKeyboardEvent) => {
    const box = at.current?.querySelector('textarea'), to = [...(at.current?.querySelectorAll<HTMLElement>('.found') ?? [])]
    const n = to.indexOf(e.target as HTMLElement)
    const does = (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k' && looks ? all
      : e.key === 'ArrowDown' && to.length && (n >= 0 || box?.selectionStart === text.length) ? () => to[Math.min(to.length - 1, n + 1)].focus()
        : n >= 0 && e.key === 'ArrowUp' ? () => (to[n - 1] ?? box)?.focus() : n >= 0 && e.key === 'Escape' ? () => box?.focus() : null
    if (does) { e.preventDefault(); does() }
  }
  return (
    <div ref={at} className="me-home__ask" onKeyDown={keys} onFocus={() => setHere(true)} onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setHere(false) }}>
      <AskBox place="home" />
      {looks && (
        <div className="me-home__found" role="group" aria-label="Found by name">
          {found.map((r) => <FoundRow key={r.key} row={r} words={words} kinds onClick={() => go(r)} />)}
          <button type="button" className="found" onClick={all}><span className="found__lead"><Icon icon={Search} /></span><span className="found__text"><b>Search everything for “{words}”</b></span><kbd className="d-kbd">Ctrl K</kbd></button>
        </div>
      )}
      <span className="d-visually-hidden" role="status">{looks && found.length ? `${found.length} found. Arrow down to go to them, Enter to ask Demido.` : ''}</span>
    </div>
  )
}

export function Home({ box }: { box: boolean }) {
  const today = useToday()
  const now = useNow((s) => s.now)
  const empty = useDeskEmpty()
  const tone = useToneOnWallpaper()
  const needs = now?.needs ?? [], recent = now?.recent ?? []
  return (
    <section className="me-home" aria-label="Home" data-under={empty ? undefined : ''} inert={!empty}>
      <h1 className="me-home__day" data-tone={tone ?? undefined}>{today}</h1>
      {box && <AskOrFind />}
      <div className="me-home__cards">
        {needs.length > 0 && (
          <section className="me-home__card"><h2 className="desk-label">Needs you{now!.needs_in_all > 4 && <span>{now!.needs_in_all}</span>}</h2>{needs.slice(0, 4).map((n) => <NeedRow key={`${n.kind}${n.of}${n.chat ?? ''}`} n={n} />)}</section>
        )}
        {recent.length > 0 && (
          <section className="me-home__card">
            <h2 className="desk-label">Go on with</h2>
            {recent.slice(0, 4).map((r) => (
              <button key={r.session} type="button" className="me-need" onClick={() => open(`/sessions/${r.session}`)}>
                <span className="me-need__lead">{r.answering ? <Glyph name="task-running" busy tone="live" /> : <Icon icon={MessageSquare} size="sm" />}</span>
                <span className="me-need__text"><b>{r.title}</b></span>
                <span className="me-need__when">{r.answering ? 'now' : shortTime(r.at)}</span>
              </button>
            ))}
          </section>
        )}
        {now && !needs.length && !recent.length && (
          <section className="me-home__card">
            <h2 className="desk-label">Start with</h2>
            <button type="button" className="me-need" onClick={() => open('/models')}><span className="me-need__lead"><Glyph name="model-unloaded" /></span><span className="me-need__text"><b>Choose a model</b><small>One that fits this computer</small></span></button>
            <button type="button" className="me-need" onClick={() => open('/schedules')}><span className="me-need__lead"><Icon icon={CalendarClock} size="sm" /></span><span className="me-need__text"><b>Set up a schedule</b><small>Something Demido does by itself, at a time you choose</small></span></button>
          </section>
        )}
      </div>
    </section>
  )
}
