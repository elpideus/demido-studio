/* The home screen (DECISIONS I28; the owner, 2026-12-29): on the desktop, over the wallpaper and under every window.
   The date, a place to ask, what waits for the person, what to go on with. A setting turns it off. */
import { useEffect, useState } from 'react'
import { CalendarClock, MessageSquare } from 'lucide-react'
import { useNow } from '@/data/desk'
import { Glyph, Icon } from '@/ui'
import { AskBox, NeedRow, useDeskEmpty } from './demido'
import { open } from './store'
import { useToneOnWallpaper } from './tone'

/** Today, told again when the day changes. */
function useToday() {
  const [day, setDay] = useState(() => new Date())
  useEffect(() => { const t = window.setInterval(() => setDay((d) => (new Date().toDateString() === d.toDateString() ? d : new Date())), 30_000); return () => window.clearInterval(t) }, [])
  return day.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' })
}
function when(at: number): string {
  const d = new Date(at), days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 86_400_000)
  if (days <= 0) return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  return days < 7 ? d.toLocaleDateString('en-GB', { weekday: 'short' }) : d.toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })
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
      {box && <AskBox place="home" />}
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
                <span className="me-need__when">{r.answering ? 'now' : when(r.at)}</span>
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
