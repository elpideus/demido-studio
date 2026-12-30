/* The emoji that Discord's servers have of their own, to write and to react with (DECISIONS G64): those of the server one
   is in, and with Nitro those of every server the person is in, as Discord's app offers them. One that Discord would not
   take from this account is shown, dimmed, and says why. */
import { createContext, useContext, useMemo, useState, type ReactNode } from 'react'
import { Popover as BasePopover } from '@base-ui/react/popover'
import { Search } from 'lucide-react'
import { Icon, Segmented, useLayer } from '@/ui'
import { EmojiPanel } from '@/ui/emoji'
import type { Server, ServerEmoji } from './servers'
import { OwnEmoji } from './words'
import './own-emoji.css'

export interface EmojiSet { id: string; name: string; emoji: ServerEmoji[] }
const NONE: EmojiSet[] = []
/** What there is where the person is now. */
export const OwnEmojiContext = createContext<EmojiSet[]>(NONE)

/** The servers whose emoji this account may use in a chat: the chat's own first. */
export function emojiFor(servers: Server[], here: string | null): EmojiSet[] {
  const of = servers.filter((s) => s.said.emoji?.length && (s.id === here || s.said.anywhere))
  return of.length ? of.sort((a, b) => Number(b.id === here) - Number(a.id === here)).map((s) => ({ id: s.id, name: s.name, emoji: s.said.emoji! })) : NONE
}
/** As a message and a reaction say one. */
export const emojiCode = (e: ServerEmoji) => `<${e.moving ? 'a' : ''}:${e.name}:${e.id}>`

export function OwnEmojiGrid({ sets, onPick }: { sets: EmojiSet[]; onPick: (e: ServerEmoji) => void }) {
  const [q, setQ] = useState('')
  const what = q.trim().toLocaleLowerCase()
  const shown = useMemo(() => sets.map((s) => ({ ...s, emoji: s.emoji.filter((e) => !what || e.name.toLocaleLowerCase().includes(what)) })).filter((s) => s.emoji.length), [sets, what])
  return (
    <div className="own">
      <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" type="search" placeholder="Search emoji by name" aria-label="Search emoji by name" autoFocus value={q} onChange={(e) => setQ(e.target.value)} /></label>
      <div className="own__all">
        {shown.map((s) => (
          <section key={s.id} aria-label={s.name}>
            <h4 className="own__name" dir="auto">{s.name}</h4>
            <div className="own__grid">
              {s.emoji.map((e) => (
                <button key={e.id} type="button" className="emoji__emoji" disabled={!e.usable} title={e.usable ? `:${e.name}:` : `:${e.name}: needs Nitro, or a role you do not have`} aria-label={`:${e.name}:`} onClick={() => onPick(e)}><OwnEmoji id={e.id} name={e.name} moving={e.moving} /></button>
              ))}
            </div>
          </section>
        ))}
        {!shown.length && <p className="app-empty">{what ? 'No emoji is called that.' : 'This server has no emoji of its own.'}</p>}
      </div>
    </div>
  )
}

/** A reaction, where servers have emoji of their own: six at hand; behind "+" every emoji, and the servers'. */
export function ServerReactionButton({ trigger, chosen, onPick, align = 'start' }: { trigger: ReactNode; chosen?: string; onPick: (emoji: string) => void; align?: 'start' | 'end' }) {
  const layer = useLayer()
  const sets = useContext(OwnEmojiContext)
  const [open, setOpen] = useState(false)
  const [all, setAll] = useState<'own' | 'every' | null>(null)
  const pick = (e: string) => { onPick(e); setOpen(false); setAll(null) }
  const own = sets.flatMap((s) => s.emoji).filter((e) => e.usable)
  return (
    <BasePopover.Root open={open} onOpenChange={(o) => { setOpen(o); if (!o) setAll(null) }}>
      <BasePopover.Trigger className="wa__action" aria-label="React">{trigger}</BasePopover.Trigger>
      <BasePopover.Portal container={layer}>
        <BasePopover.Positioner side="top" align={align} sideOffset={6} className="app-layer">
          <BasePopover.Popup className={`d-menu app-pop ${all ? 'emoji__pop' : 'emoji__quick'}`}>
            {all ? (
              <>
                {sets.length > 0 && <Segmented small fill value={all} onChange={setAll} label="Which emoji" options={[{ value: 'own', label: 'Servers’ own' }, { value: 'every', label: 'Every emoji' }]} />}
                {all === 'own' ? <OwnEmojiGrid sets={sets} onPick={(e) => pick(emojiCode(e))} /> : <EmojiPanel onPick={pick} />}
              </>
            ) : (
              <div className="emoji__quick-row">
                {['👍', '❤️', '😂', '😮'].map((e) => <button key={e} type="button" className="emoji__emoji" data-active={chosen === e ? '' : undefined} onClick={() => pick(e)}>{e}</button>)}
                {(own.length ? own.slice(0, 2).map(emojiCode) : ['😢', '🙏']).map((e, i) => <button key={e} type="button" className="emoji__emoji" data-active={chosen === e ? '' : undefined} aria-label={own[i] ? `:${own[i].name}:` : undefined} onClick={() => pick(e)}>{own[i] ? <OwnEmoji id={own[i].id} name={own[i].name} moving={own[i].moving} /> : e}</button>)}
                <button type="button" className="emoji__emoji emoji__more" aria-label="Every emoji" onClick={() => setAll(own.length ? 'own' : 'every')}>+</button>
              </div>
            )}
          </BasePopover.Popup>
        </BasePopover.Positioner>
      </BasePopover.Portal>
    </BasePopover.Root>
  )
}
