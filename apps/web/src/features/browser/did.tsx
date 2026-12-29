/* What Demido did in the browser of a session, beside its page: each thing in a line, the last first. One that is pressed
   shows all of it, and the page as it was then. */
import { useMemo, useState } from 'react'
import { useNavigate } from 'react-router'
import { Eye, Globe, KeyRound, Keyboard, MessageSquare, MousePointerClick, ScrollText, SquareCode, type LucideIcon } from 'lucide-react'
import { useOpenSession, useReal, type CoreStep } from '@/data/real-sessions'
import { pictureUrl } from '@/features/sessions/panels'
import { told } from '@/features/sessions/said'
import { Button, Empty, Glyph, Icon, Skeleton } from '@/ui'
import { longTime, shortTime } from '@/ui/format'
import { Some } from '@/ui/list'
import { readable } from './words'

const SIGNS: Record<string, LucideIcon> = { open_page: Globe, press: MousePointerClick, type_text: Keyboard, run_script: SquareCode, page_log: ScrollText, show_page: Eye, use_sign_ins: KeyRound }
/** Its name, for a program that knows Demido's tools by another. */
const toolOf = (s: CoreStep) => s.tool.replace(/^mcp__demido__|^demido_/, '')

interface Done { id: string; at: number; step: CoreStep }

export function Did({ session }: { session: string }) {
  const detail = useOpenSession(session)
  const working = useReal((s) => s.working)
  const navigate = useNavigate()
  const all = useMemo(() => (detail?.messages ?? []).flatMap((m): Done[] => (working[m.id]?.steps ?? m.steps ?? []).map((step, i) => ({ id: `${m.id} ${i}`, at: m.created_at, step })).filter((d) => toolOf(d.step) in SIGNS)).reverse(), [detail?.messages, working])
  if (!detail) return <Skeleton rows={4} lead />
  if (!all.length) return <Empty icon={Globe} title="Nothing yet" text="What Demido opens, presses and types here is told in this list." action={<Button size="sm" onClick={() => navigate(`/sessions/${encodeURIComponent(session)}`)}><Icon icon={MessageSquare} size="sm" />Its session</Button>} />
  return <ul className="br-did"><Some of={all}>{(d) => <One key={d.id} session={session} did={d} />}</Some></ul>
}

function One({ session, did: { at, step } }: { session: string; did: Done }) {
  const [open, setOpen] = useState(false)
  const { words, about } = told(step)
  const said = [words, about].filter(Boolean).join(' ')
  const page = step.page
  const bad = step.state === 'failed' || step.state === 'refused'
  return (
    <li className="br-did__one" data-open={open ? '' : undefined}>
      <button type="button" className="br-did__line" aria-expanded={open} title={open ? undefined : said} onClick={() => setOpen(!open)}>
        <span className="br-did__sign" data-bad={bad ? '' : undefined}>{step.state === 'running' ? <Glyph name="task-running" busy tone="live" /> : <Icon icon={SIGNS[toolOf(step)]} size="sm" />}</span>
        <span className="br-did__words" dir="auto">{said}</span>
        <time className="br-did__at" dateTime={new Date(at).toISOString()} title={longTime(at)}>{shortTime(at)}</time>
        {page && <span className="br-did__page" dir="auto">{page.title || readable(page.address)}</span>}
      </button>
      {open && (
        <div className="br-did__all">
          {page && <p className="br-did__address">{page.address}</p>}
          {bad && step.result && <p>{step.result}</p>}
          {step.picture && <img src={pictureUrl(session, step.picture)} alt={`The page as Demido saw it: ${page?.title || page?.address || ''}`} loading="lazy" />}
          {!page && !step.picture && !bad && <p>{step.state === 'waiting' ? 'It waits for your yes, in its session.' : 'Nothing more is kept of it.'}</p>}
        </div>
      )}
    </li>
  )
}
