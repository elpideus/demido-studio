/* The session's browser, live beside its conversation (DECISIONS Z12 to Z16): the same tabs, tools and page as in the
   Browser, for the person to watch, to take over, and to mark for the model. */
import { Maximize2, Minimize2, X } from 'lucide-react'
import { useLive } from '@/features/browser/live'
import { Stage } from '@/features/browser/stage'
import { Start } from '@/features/browser/start'
import { Strip, Toolbar, useControls } from '@/features/browser/toolbar'
import { Button, Icon, Tip } from '@/ui'
import '@/features/browser/browser.css'

interface Beside { session: string; wide: boolean; onWide: () => void; onClose: () => void; leaving?: boolean; resume?: string }

/** `resume`: where the model last was, to go back to when the browser comes up empty. */
export const LiveBrowser = (props: Beside) => <Panel key={props.session} {...props} />

function Panel({ session, wide, onWide, onClose, leaving, resume }: Beside) {
  const live = useLive(session, resume)
  const controls = useControls(live)
  const size = wide ? 'Beside the conversation' : 'Whole view'
  return (
    <aside className="panel br-beside" aria-label="Browser" data-leaving={leaving ? '' : undefined} onKeyDown={(e) => { if (!e.defaultPrevented && controls.press(e)) e.preventDefault() }}>
      <header className="panel__head">
        <Strip live={live} />
        <Tip label={size}><Button size="sm" variant="ghost" iconOnly aria-label={size} onClick={onWide}><Icon icon={wide ? Minimize2 : Maximize2} size="sm" /></Button></Tip>
        <Tip label="Close"><Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} size="sm" /></Button></Tip>
      </header>
      <Toolbar live={live} controls={controls} />
      <Stage live={live} press={controls.press} profile={controls.signs.profile} start={<Start live={live} />} />
    </aside>
  )
}
