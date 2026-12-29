/* The talk with Demido (DECISIONS I27, I45): a window as every other in the dock and bar layouts, and in the panel layout
   when it is taken out of the panel; a small panel over what is there in a window out of Demido and in the classic view. */
import { useContext, useEffect, useRef } from 'react'
import { useTalk } from '@/data/desk'
import { HoldContext, useHolds } from '@/data/holds'
import { AskBox, Doing, MOOD, NoModel, Orb, Talk, TalkActs, useMood, useNoModel } from './demido'
import { hideTalk, showTalk, useAsking } from './asking'
import { gap, useDesk } from './store'
import { useLayout } from './themes'
import { OwnWindow } from './views'
import './talk.css'

function Said({ most }: { most: number }) {
  const session = useTalk((s) => s.session)
  const mood = useMood()
  return session
    ? <div className="me-talkwin__said"><Talk before /></div>
    : <div className="me-talkwin__said" data-empty=""><Orb size="4rem" /><b>{MOOD[mood]}</b><p>Ask anything, or give it a task.</p><Doing most={most} /></div>
}

/** What the talk's window holds. `box`: with the place to ask; the bar layout has it in the bar. */
function TalkIn({ box }: { box: boolean }) {
  const win = useContext(HoldContext)
  const out = useDesk((s) => Boolean(s.wins.find((w) => w.id === win)?.out))
  const session = useTalk((s) => s.session)
  // What a model did is said here, so no model closes it (I44).
  useHolds(() => 'talk')
  return (
    <div className="me-talkwin">
      <Said most={4} />
      {session && <Doing most={2} />}
      <NoModel />
      {(box || out) && <AskBox place="dock" focus />}
    </div>
  )
}

/** The talk's window, there while the talk is shown. `box`: whether the place to ask is in it. */
export function TalkWindow({ box }: { box: boolean }) {
  const { at, side } = useLayout()
  const open = useTalk((s) => s.open), session = useTalk((s) => s.session), sending = useTalk((s) => s.sending)
  const { apart, inside } = useAsking()
  // In the bar layout the box is the bar's own: the window is for an answer, or to say that a model is missing.
  const none = useNoModel()
  const shown = at === 'panel' ? apart : open && !inside && (box || Boolean(session) || none)
  // What was asked is answered where it can be seen.
  useEffect(() => { if (sending && !inside) showTalk() }, [sending, inside])
  if (!shown) return null
  /** Beside Demido's mark in the dock, over the middle of the bar, at the side the panel is on. */
  const place = (size: { w: number; h: number }) => {
    const { area } = useDesk.getState(), g = gap()
    const right = area.w - size.w - g, bottom = area.h - size.h - g
    return at === 'bar' ? { x: Math.round((area.w - size.w) / 2), y: side === 'top' ? g : bottom } : at === 'panel' ? { x: right, y: g } : { x: side === 'right' ? right : g, y: side === 'bottom' ? bottom : g }
  }
  return <OwnWindow name="talk" kind="demido" of="" title="Demido" icon={DemidoIcon} at={place} tools={<TalkActs />} onClose={() => (at === 'panel' ? useAsking.setState({ apart: false }) : hideTalk())} body={<TalkIn box={box || at === 'panel'} />} />
}
const DemidoIcon = () => <Orb size="1.125rem" />

/** The same over what is there: in a window out of Demido, and in the classic view. */
export function AskOver() {
  const at = useRef<HTMLElement>(null)
  return (
    <section ref={at} className="me-askover" role="dialog" aria-label="Demido" onKeyDown={(e) => { if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); hideTalk() } }}>
      <header className="me-askover__head"><b>Demido</b><span className="app-spacer" /><TalkActs onClose={hideTalk} /></header>
      <Said most={3} />
      <NoModel />
      <AskBox place="dock" focus />
    </section>
  )
}
