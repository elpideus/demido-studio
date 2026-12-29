/* The narrow bars between a chat's name and its messages: a forum's topics, the pinned messages. And what is in place of the
   message box where nothing can be written, or where several messages are being chosen. */
import type { ReactNode } from 'react'
import { Copy, Forward, Lock, Pin, Trash2, X } from 'lucide-react'
import { Button, cx, Icon, Tip } from '@/ui'
import { plural } from '@/ui/format'
import { Unread } from '@/ui/list'
import type { Topic } from './chat'

export function Topics({ topics, topic, onChoose }: { topics: Topic[]; topic: string | null; onChoose: (id: string | null) => void }) {
  return (
    <div className="wa__topics" role="tablist" aria-label="Topics">
      <button type="button" role="tab" aria-selected={!topic} className="chats__chip" onClick={() => onChoose(null)}>All</button>
      {topics.filter((t) => !t.hidden || t.id === topic).map((t) => (
        <button key={t.id} type="button" role="tab" aria-selected={topic === t.id} className="chats__chip" onClick={() => onChoose(t.id)}>
          <span className="wa__topic-dot" style={{ background: `#${(t.color || 0x6fb9f0).toString(16).padStart(6, '0')}` }} />
          {t.closed && <Icon icon={Lock} size="sm" label="Closed" />}<span dir="auto">{t.title}</span><Unread n={t.unread} />
        </button>
      ))}
    </div>
  )
}

export function Pinned({ at, of, text, onJump, onUnpin }: { at: number; of: number; text: string; onJump: () => void; onUnpin: () => void }) {
  return (
    <div className="wa__pinbar">
      <button type="button" className="wa__pinbar-main" onClick={onJump}>
        <Icon icon={Pin} size="sm" />
        <span className="wa__pinbar-text"><strong>{of > 1 ? `Pinned ${at + 1} of ${of}` : 'Pinned'}</strong><span dir="auto">{text}</span></span>
      </button>
      <Tip label="Unpin" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Unpin" onClick={onUnpin}><Icon icon={X} size="sm" /></Button></Tip>
    </div>
  )
}

const Do = ({ icon, label, run, danger }: { icon: typeof Copy; label: string; run?: () => void; danger?: boolean }) => (
  <Button size="sm" variant="ghost" className={cx(danger && 'wa__chosen-danger')} disabled={!run} onClick={run}><Icon icon={icon} size="sm" /><span>{label}</span></Button>
)
/** Several messages are chosen: what can be done with all of them. */
export function Chosen({ n, onCopy, onForward, onForget, onDelete, onEnd }: { n: number; onCopy?: () => void; onForward?: () => void; onForget?: () => void; onDelete?: () => void; onEnd: () => void }) {
  return (
    <div className="wa__compose">
      <div className="wa__box wa__chosen" role="toolbar" aria-label="The chosen messages" onKeyDown={(e) => { if (e.key === 'Escape') { e.preventDefault(); onEnd() } }}>
        <Button size="sm" variant="ghost" iconOnly autoFocus aria-label="Stop choosing" onClick={onEnd}><Icon icon={X} /></Button>
        <span className="wa__chosen-n" role="status">{n ? `${plural(n, 'message')} chosen` : 'Press the messages you want'}</span>
        <Do icon={Copy} label="Copy" run={onCopy} />
        {onForward && <Do icon={Forward} label="Forward" run={onForward} />}
        {onForget && <Do icon={Trash2} label="Delete for me" run={onForget} />}
        {onDelete && <Do icon={Trash2} label="Delete for everyone" run={onDelete} danger />}
      </div>
    </div>
  )
}

/** Nothing can be written here, and why. */
export const Shut = ({ children, actions }: { children: ReactNode; actions?: ReactNode }) => <div className="wa__shut"><p>{children}</p>{actions && <span className="wa__shut-do">{actions}</span>}</div>
