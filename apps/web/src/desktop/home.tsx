/* The home screen (DECISIONS I28; the owner, 2026-12-29): on the desktop, over the wallpaper and under every window.
   The date, a place to ask, what waits for the person, what to go on with. A setting turns it off. */
import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from 'react'
import { Box, CalendarClock, Mail, MessageCircle, MessageSquare, NotebookPen, Search } from 'lucide-react'
import { useApps } from '@/data/apps'
import { ASKED, useNow, type Recent, type Working } from '@/data/desk'
import { dropDraft, useDraft } from '@/data/drafts'
import { placeIdOf, readPlaces, usePlaces, watchPlaces, whereOf, type Place } from '@/data/places'
import { fileAddress } from '@/features/files/acts'
import { entryAt, signOf } from '@/features/files/kinds'
import { useRecent, type Recent as Opened } from '@/features/files/recent'
import { isNote, noteName, noteUrl } from '@/features/vault/links'
import { Icon } from '@/ui'
import { namedDay, shortTime } from '@/ui/format'
import { AskBox, DoingRow, Needs, useDeskEmpty, useDoing } from './demido'
import { entries } from './entries'
import { grouped, type Row } from './found'
import { FoundRow, isAsked, showLauncher, useFound } from './launcher'
import { open } from './store'
import { useToneOnWallpaper } from './tone'

/** Today, told again when the day changes. */
function useToday() {
  const [day, setDay] = useState(() => new Date())
  useEffect(() => { const t = window.setInterval(() => setDay((d) => (new Date().toDateString() === d.toDateString() ? d : new Date())), 30_000); return () => window.clearInterval(t) }, [])
  return namedDay(day.getTime())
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

/** Where to begin, on a desktop with nothing of the person's in it yet. */
const START = [
  { path: '/models', icon: Box, title: 'Choose a model', sub: 'One that fits this computer' },
  { path: '/email', icon: Mail, title: 'Add your mail', sub: 'Read and write it here' },
  { path: '/messages/whatsapp', icon: MessageCircle, title: 'Connect your chats', sub: 'WhatsApp, Telegram and Discord' },
  { path: '/schedules', icon: CalendarClock, title: 'Set up a schedule', sub: 'Something Demido does by itself, at a time you choose' },
]

/** How many of each card are shown before "Show all". */
const FEW = 4
interface GoOn { key: string; path: string; title: string; sub?: string; lead: ReactNode; at: number; /** At work: drawn with what it does and its stop. */ now?: Working }
const ofSession = (r: Recent): GoOn => ({ key: r.session, path: `/sessions/${r.session}`, title: r.title, at: r.at, lead: <Icon icon={MessageSquare} size="sm" /> })
const ofWork = (w: Working): GoOn => ({ key: w.session, path: `/sessions/${w.session}`, title: w.title, at: 0, now: w, lead: null })
function ofFile(r: Opened, place: Place): GoOn {
  const note = place.kind === 'vault' && isNote(r.entry.path), id = placeIdOf(r.where)
  return {
    key: `${r.where} ${r.entry.path}`, at: r.at, sub: `${note ? 'Note' : 'File'} in ${place.name}`,
    path: note ? noteUrl(id, r.entry.path) : fileAddress(id, { path: r.entry.path, kind: 'file' }), title: note ? noteName(r.entry.path) : r.entry.name,
    lead: <Icon icon={note ? NotebookPen : signOf(entryAt(r.entry.path))} size="sm" />,
  }
}
/** What is at work, then what the person was last at: sessions, and the files and notes they opened, the last first. Null
    until both are known. What is in a folder that is no place of Demido's any more is left out. */
function useGoOn(works: boolean): GoOn[] | null {
  const sessions = useNow((s) => s.now?.recent)
  const working = useDoing()
  const opened = useRecent((s) => s.list)
  const { places, problem } = usePlaces()
  const some = opened.length > 0
  useEffect(() => { if (some && !places) { watchPlaces(); void readPlaces() } }, [some]) // eslint-disable-line react-hooks/exhaustive-deps
  if (!sessions || (some && !places && !problem)) return null
  const files = opened.flatMap((r) => { const p = places?.find((x) => whereOf(x) === r.where && !x.missing); return p ? [ofFile(r, p)] : [] })
  const rest = [...sessions.filter((s) => !working.some((w) => w.session === s.session)).map(ofSession), ...files].sort((a, b) => b.at - a.at)
  return [...(works ? working.map(ofWork) : []), ...rest].slice(0, Math.max(12, works ? working.length : 0))
}

/** A card with its first few, and the rest when asked for. */
function Card({ title, count, all, children }: { title: string; count?: number; all: number; children: (most: number) => ReactNode }) {
  const [whole, setWhole] = useState(false)
  return (
    <section className="me-home__card" aria-label={title}>
      <h2 className="desk-label">{title}{count !== undefined && <span>{count}</span>}</h2>
      <div className="me-home__rows" data-whole={whole ? '' : undefined}>{children(whole ? all : FEW)}</div>
      {all > FEW && <button type="button" className="me-doing__more" aria-expanded={whole} onClick={() => setWhole(!whole)}>{whole ? 'Show fewer' : `Show ${all - FEW} more`}</button>}
    </section>
  )
}

/** `works`: what is at work is said here. A layout with a part of its own for that says it there, and it is not said twice. */
export function Home({ box, works }: { box: boolean; works: boolean }) {
  const today = useToday()
  const now = useNow((s) => s.now)
  const empty = useDeskEmpty()
  const tone = useToneOnWallpaper()
  const needs = now?.needs ?? [], recent = useGoOn(works)
  return (
    <section className="me-home" aria-label="Home" data-under={empty ? undefined : ''} inert={!empty}>
      <h1 className="me-home__day" data-tone={tone ?? undefined}>{today}</h1>
      {box && <AskOrFind />}
      <div className="me-home__cards">
        {needs.length > 0 && <Card title="Needs you" count={now!.needs_in_all > FEW ? now!.needs_in_all : undefined} all={needs.length}>{(most) => <Needs of={needs} most={most} inAll={most >= needs.length ? now!.needs_in_all : 0} />}</Card>}
        {recent && recent.length > 0 && (
          <Card title="Go on with" all={recent.length}>{(most) => recent.slice(0, most).map((r) => r.now ? <DoingRow key={r.key} w={r.now} /> : (
            <button key={r.key} type="button" className="me-need" onClick={() => open(r.path)}>
              <span className="me-need__lead">{r.lead}</span>
              <span className="me-need__text"><b>{r.title}</b>{r.sub && <small>{r.sub}</small>}</span>
              <span className="me-need__when">{shortTime(r.at)}</span>
            </button>
          ))}</Card>
        )}
        {now && !needs.length && recent?.length === 0 && (
          <section className="me-home__card">
            <h2 className="desk-label">Start with</h2>
            {START.map((x) => (
              <button key={x.path} type="button" className="me-need" onClick={() => open(x.path)}>
                <span className="me-need__lead"><Icon icon={x.icon} size="sm" /></span><span className="me-need__text"><b>{x.title}</b><small>{x.sub}</small></span>
              </button>
            ))}
          </section>
        )}
      </div>
    </section>
  )
}
