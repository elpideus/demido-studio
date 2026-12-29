/* What is shown while Demido is away (absence.ts): one card, at the top with the notices, the same wherever one is. It
   says what is known, what is safe, and after a while what to do; and it goes when Demido answers again. */
import { useEffect, useRef } from 'react'
import { announce } from '@/data/announce'
import { inTheDesktopApp } from '@/data/schedules'
import { toast } from '@/data/toasts'
import { Button, Glyph, useLeaving } from '@/ui'
import { keepWindow, useAway, useOffline, type Away } from './absence'
import { Command } from './command'
import { NOT_ANSWERING } from './known'
import { versionName } from '@/features/updates/words'
import { reloadWindow } from './reload'
import './away.css'

/** `start`: how to start it is said too. */
export interface AwayWords { title: string; text: string; start?: boolean }
const SAFE = 'What you typed stays here, and what a model had already written is kept.'

export function wordsOf(away: Away, long: boolean, offline: boolean): AwayWords {
  if (away.is === 'newer') return { title: `Demido is now version ${versionName(away.version)}`, text: 'This window is still from the version before. Load it again when it suits you: messages you have not sent stay.' }
  if (offline) return { title: 'This device is offline', text: `Demido is on another computer, and goes on there. ${away.is === 'lost' ? SAFE : 'This window goes on by itself when the network is back.'}` }
  if (away.is === 'waiting') return { title: NOT_ANSWERING, text: 'It may still be starting. This window goes on by itself as soon as it answers.', start: long }
  switch (away.reason) {
    case 'stopped': return { title: 'Demido was stopped', text: `${SAFE} Schedules wait until it is started again.`, start: true }
    case 'ended': return { title: 'Demido has ended', text: `Its computer ended it: it may be turning off, or starting again. ${SAFE}`, start: true }
    case 'restarting': return long
      ? { title: 'Demido has not come back', text: `It was starting again, and takes longer than it should. ${SAFE}`, start: true }
      : { title: 'Demido is starting again…', text: `It was asked to. This window goes on by itself in a moment. ${SAFE}` }
    case 'updating': return long
      ? { title: 'Demido has not come back after its update', text: `When the new version does not come up, the one before comes back by itself. That takes longer than it should. ${SAFE}`, start: true }
      : { title: away.version ? `Demido is changing to version ${versionName(away.version)}…` : 'Demido is being updated…', text: `It starts again as the new version, and this window goes on by itself. ${SAFE}` }
    case 'back': return long
      ? { title: 'Demido has not come back', text: `It was going back to the version before, and takes longer than it should. ${SAFE}`, start: true }
      : { title: away.version ? `Demido is going back to version ${versionName(away.version)}…` : 'Demido is going back to the version before…', text: `It starts again in a moment, and this window goes on by itself. ${SAFE}` }
    default: return { title: NOT_ANSWERING, text: SAFE, start: long }
  }
}

/** The desktop app hears of this address, starts Demido where none runs, and goes nowhere (its `joining.rs`). */
const startHere = () => { window.location.href = 'demido-shell:again' }

export function AwayCard() {
  const { away, long } = useAway()
  const [shown, leaving] = useLeaving(away)
  const offline = useOffline()
  const words = shown && wordsOf(shown, long, offline)
  const told = away && words ? `${words.title} ${words.text}` : ''
  const was = useRef(false)
  useEffect(() => {
    if (told) announce(told)
    else if (was.current) announce('Demido answers again.')
    was.current = Boolean(told)
  }, [told])
  if (!shown || !words) return null
  const newer = shown.is === 'newer', stopped = shown.is === 'lost' && (shown.reason === 'stopped' || shown.reason === 'ended')
  return (
    <section className="away" aria-label={words.title} data-leaving={leaving ? '' : undefined}>
      <Glyph name={newer ? 'task-done' : stopped ? 'task-pending' : 'task-running'} busy={!newer && !stopped} size="1.25rem" />
      <div className="away__text">
        <p className="away__title">{words.title}</p>
        <p className="away__more">{words.text}</p>
        {words.start && inTheDesktopApp() && <div className="away__acts"><Button size="sm" variant="primary" onClick={startHere}>Start Demido</Button></div>}
        {words.start && !inTheDesktopApp() && <p className="away__more">To start it, open the Demido app on the computer it runs on, or run <Command>demido serve</Command> there in a terminal. If it cannot start, it says why, and <Command>demido log</Command> what came before.</p>}
        {newer && (
          <div className="away__acts">
            <Button size="sm" variant="primary" onClick={() => void reloadWindow().then((done) => { if (!done) toast('Demido is not answering. Try again in a moment.', undefined, 'task-failed') })}>Load it again</Button>
            <Button size="sm" variant="ghost" onClick={keepWindow}>Later</Button>
          </div>
        )}
      </div>
    </section>
  )
}
