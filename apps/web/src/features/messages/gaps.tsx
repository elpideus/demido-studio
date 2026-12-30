/* Where messages of a chat are missing: they came while Demido was not connected. The core marks the message before the
   gap, and gives what is in it a page at a time, from its newer end. */
import { useEffect } from 'react'
import { CloudDownload } from 'lucide-react'
import { Button, Glyph, Icon } from '@/ui'
import { useSeen } from './carried'
import type { Line } from './chat'
import './delivery.css'

/** The core's list of the newest starts after the last gap once there are this many after it (its history.rs). */
const SCREEN = 50

/** A chat's order, as the core keeps it: by time, and within one time by number. */
const inOrder = (a: Line, b: Line) => a.at - b.at || a.id.length - b.id.length || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)

/** The newest messages as they are now, under the older ones that are shown already. Where the two do not meet, there may
    be some between them, and that is marked: asked for, they come, or it is known that there are none. */
export function joined(was: Line[] | undefined, now: Line[]): Line[] {
  if (!now.length) return now
  const older = (was ?? []).filter((o) => o.at < now[0].at)
  const last = older.at(-1)
  if (last && !last.gap && now.length >= SCREEN && !was!.some((o) => o.id === now[0].id)) older[older.length - 1] = { ...last, gap: true }
  return [...older, ...now]
}

/** What came of a gap, put in its place. What the core says of a message now is what is so. */
export function filled(was: Line[], got: Line[]): Line[] {
  const now = new Map(got.map((l) => [l.id, l]))
  return [...was.filter((l) => !now.has(l.id)), ...got].sort(inOrder)
}

/** A page of older messages put among those shown, to bring one of them into view. Where it does not reach the next one
    shown, there may be some between them, and that is marked as above. */
export function around(was: Line[], got: Line[]): Line[] {
  const last = got.at(-1)
  if (!last) return was
  const had = was.find((l) => l.id === last.id)
  const open = had ? had.gap : was.some((l) => inOrder(l, last) > 0)
  return filled(was, open ? [...got.slice(0, -1), { ...last, gap: true }] : got)
}

/** What comes after a message, put under it: somebody reads an old part of the chat and comes down. It closes the gap once it
    reaches the next one shown. */
export function below(was: Line[], after: string, got: Line[]): Line[] {
  const at = was.findIndex((l) => l.id === after)
  if (at < 0) return was
  const next = was[at + 1], last = got.at(-1)
  const meets = !last || !next || got.some((l) => l.id === next.id)
  return filled(was.map((l) => (l.id === after ? { ...l, gap: false } : l)), meets ? got : [...got.slice(0, -1), { ...last, gap: true }])
}

/** `asked`: the phone was asked, and sends them as it can. `failed`: they could not be asked for now. */
export type GapState = 'loading' | 'asked' | 'failed'

/** The line between two messages where some are missing. They are asked for as it comes into view, and by its button. */
export function Gap({ state, before, onLoad }: { state: GapState | undefined; before: number; onLoad: () => void }) {
  const [ref, seen] = useSeen<HTMLDivElement>('0px')
  // Again when a page came and some are still missing; not again and again when none can come.
  useEffect(() => { if (seen && !state) onLoad() }, [seen, state, before])
  return (
    <div className="gap" ref={ref} role="group" aria-label="Some messages are missing here">
      {state === 'loading' ? <span className="gap__said"><Glyph name="task-running" busy />Loading the missing messages…</span>
        : <>
          <span className="gap__said">{state === 'asked' ? 'Asked of your phone. They come here as it sends them.' : state === 'failed' ? 'The missing messages could not be loaded.' : 'Some messages are missing here'}</span>
          <Button size="sm" variant="ghost" onClick={onLoad}><Icon icon={CloudDownload} size="sm" />{state ? 'Try again' : 'Load them'}</Button>
        </>}
    </div>
  )
}
