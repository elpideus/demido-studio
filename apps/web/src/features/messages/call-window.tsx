/* A call that goes on, in a window of its own (DECISIONS I45): moved, made larger, taken to another screen, as any window.
   Closing it does not hang up, and nobody but the person does: it is put down, and its card stays over the desktop, with
   the time, Hang up, and the way back to the window; so it does while the window lies unseen behind another. In the classic view, which has no windows, the card is all there is. */
import type { ReactNode } from 'react'
import { Maximize2, Phone, Video } from 'lucide-react'
import { useHolds } from '@/data/holds'
import { focus, useDesk, type Win } from '@/desktop/store'
import { OwnWindow, useHasWindows } from '@/desktop/views'
import { Button, Icon, Tip } from '@/ui'
import './call-window.css'

const order = (w: Win) => (w.pinned ? 100_000 : 0) + w.z
/** Whether nothing is to be seen of a window: put down, or wholly behind another. */
const unseen = (w: Win, all: Win[]) => w.minimized || (!w.out && all.some((o) => o !== w && !o.minimized && !o.out && order(o) > order(w) && o.x <= w.x && o.y <= w.y && o.x + o.w >= w.x + w.w && o.y + o.h >= w.y + w.h))

/** `card`: who it is, how long, and what can be done, with room for one more button. `video`: the pictures, when there are any. */
export function CallWindow({ name, service, card, video }: { name: string; service: string; card: (more?: ReactNode) => ReactNode; video: ReactNode }) {
  const windows = useHasWindows()
  const down = useDesk((s) => s.wins.find((w) => w.view?.kind === 'call' && unseen(w, s.wins))?.id)
  if (!windows) return <>{video}{card()}</>
  return (
    <>
      <OwnWindow name="call" kind="call" of={`messages/${service}`} title={`Call with ${name}`} icon={video ? Video : Phone} onClose={() => 'stay'} body={<Held><div className="call-window" data-video={video ? '' : undefined}>{video}{card()}</div></Held>} />
      {down && card(<Tip label="Show the call"><Button size="sm" variant="ghost" iconOnly aria-label="Show the call" onClick={() => focus(down)}><Icon icon={Maximize2} size="sm" /></Button></Tip>)}
    </>
  )
}
/** No model closes a window with a call in it (I44). */
function Held({ children }: { children: ReactNode }) {
  useHolds(() => 'call')
  return children
}
