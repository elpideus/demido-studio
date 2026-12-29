/* A message on its way, or one that did not go, as its chat shows it: in its bubble from the moment it is sent, dimmed
   and with a clock; and when it did not go, what is the matter under it, and what can be done (outbox.ts). */
import { useEffect, useState, type CSSProperties } from 'react'
import { useNavigate } from 'react-router'
import { CircleAlert, CircleHelp, Clock, Copy, FileText, Forward, Pencil, RotateCcw, Trash2 } from 'lucide-react'
import { Button, ContextMenu, Icon, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { longTime, stamp } from '@/ui/format'
import { hueOf } from '@/ui/list'
import { Carried, Sticker, tinyUrl } from './carried'
import { hasPicture, wayOf } from './chat'
import { fileOf } from './kept-files'
import { fresh, letGo, putBack, tryAgain, type Unsent } from './outbox'
import { Picture } from './picture'
import type { Standing } from './standing'
import { Words } from './words'
import './delivery.css'

/** Its own file's address, to show it from here: `null` while it is looked for, and where this browser has none. */
function useOwnFile(item: Unsent): string | null {
  const [url, setUrl] = useState<string | null>(null)
  useEffect(() => {
    if (!item.file) return
    let gone = false, made = ''
    void fileOf(item.key).then((file) => { if (file && !gone) { made = URL.createObjectURL(file); setUrl(made) } })
    return () => { gone = true; if (made) URL.revokeObjectURL(made) }
  }, [item.key])
  return url
}

/** What it carries, as the chat will show it. */
function Carrying({ item, service, onOpen }: { item: Unsent; service: string; onOpen: (src: string, kind: 'image' | 'video') => void }) {
  const { media, of, src } = item.look
  const url = useOwnFile(item)
  if (!media) return null
  if (src) return media.kind === 'gif' ? <video className="wa__photo" src={src} autoPlay loop muted playsInline aria-label="A GIF" /> : <Sticker src={src} format={media.format} emoji={media.emoji} />
  if (media.kind === 'poll') return <div className="wa__poll"><strong className="wa__poll-q">{media.question}</strong><ul className="wa__poll-answers">{media.answers?.map((a) => <li key={a.text} className="uns__answer">{a.text}</li>)}</ul></div>
  const tiny = tinyUrl(media.thumb)
  // Until its file is found: its small picture, at its size, so that nothing moves when it is; or its name.
  if (!of && !url && media.kind !== 'voice' && media.kind !== 'document') {
    return tiny && media.width && media.height
      ? <span className="wa__photo" style={{ aspectRatio: `${media.width} / ${media.height}`, backgroundImage: `url(${tiny})` }} />
      : <span className="wa__doc"><span className="wa__doc-icon"><Icon icon={FileText} /></span><span className="wa__doc-text"><strong>{media.name ?? 'A file'}</strong></span></span>
  }
  return <Carried line={{ chat: of?.chat ?? item.chat, id: of?.id ?? item.key, mine: true, media }} account={item.account} service={service} local={of ? undefined : url ?? ''} onOpen={onOpen} />
}

/** Why it is not there, in words for the person, and what happens by itself. */
export function whyNot(item: Unsent, service: string, standing: Standing | null, waits: boolean): string {
  if (item.state === 'unknown') return item.code === 'no_answer' && fresh(item) ? 'Demido stopped answering while this was sent. It goes on by itself when Demido is back.' : item.why ?? ''
  const not = item.what === 'story' ? 'Not posted.' : 'Not sent.'
  if (waits) return 'Waits for the message before it.'
  if (item.behind) return `${not} It waited for the message before it.`
  if (item.code === 'locked' || (item.code === 'unreachable' && standing?.state === 'locked' && standing.again_at === null)) return `${not} The vault is locked: unlock it, then try again.`
  if (item.code === 'keyring' || (item.code === 'unreachable' && standing?.state === 'locked')) return `${not} This computer’s keyring is locked: unlock it, then try again.`
  if (item.code === 'unreachable' && standing && (standing.state === 'waiting' || standing.state === 'connecting') && fresh(item)) return `Not sent yet: ${service} is not connected. It goes by itself when it is.`
  return `${not} ${item.why ?? ''}`.trim()
}

/** Under a message that did not go: why, and what to do. `onEdit`: where it can go back to be changed. */
export function UnsentNote({ item, service, standing, waits, onEdit }: { item: Unsent; service: string; standing: Standing | null; waits: boolean; onEdit?: () => void }) {
  const navigate = useNavigate()
  const [, look] = useState(0)
  const soon = fresh(item)
  // What is said changes once it is too long ago to go by itself.
  useEffect(() => { if (!soon) return; const t = setTimeout(() => look((n) => n + 1), 60_000); return () => clearTimeout(t) })
  if (item.state !== 'failed' && item.state !== 'unknown') return null
  const unknown = item.state === 'unknown'
  const vault = item.code === 'locked' || (item.code === 'unreachable' && standing?.state === 'locked' && standing.again_at === null)
  return (
    <div className="uns__note" data-tone={waits || unknown ? 'unsure' : undefined}>
      <span className="uns__why"><Icon icon={waits ? Clock : unknown ? CircleHelp : CircleAlert} size="sm" /><span>{whyNot(item, service, standing, waits)}</span></span>
      <span className="uns__do">
        {vault && <Button size="sm" variant="ghost" onClick={() => navigate('/providers')}>Unlock…</Button>}
        {!waits && <Button size="sm" variant="ghost" onClick={() => tryAgain(item.key)}><Icon icon={RotateCcw} size="sm" />Try again</Button>}
        {!unknown && onEdit && <Button size="sm" variant="ghost" onClick={onEdit}><Icon icon={Pencil} size="sm" />Edit</Button>}
        <Button size="sm" variant="ghost" onClick={() => letGo(item.key)}><Icon icon={Trash2} size="sm" />{unknown ? 'Remove' : 'Delete'}</Button>
      </span>
    </div>
  )
}

/** The clock of a message on its way; nothing on one that did not go, which says so itself. */
export const OnItsWay = ({ item }: { item: Unsent }) => <><time title={longTime(item.at)}>{stamp(item.at)}</time>{item.state === 'queued' || item.state === 'sending' ? <Icon icon={Clock} size="sm" label={item.state === 'queued' ? 'Waiting to be sent' : 'Being sent'} /> : null}</>

/** What can be done with a message that is not in its chat yet. */
const menuOf = (item: Unsent): MenuEntry[] => [
  ...(item.look.text ? [{ label: 'Copy', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(item.look.text) }] : []),
  ...(item.state === 'queued' ? [{ label: 'Do not send', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => letGo(item.key) }] : []),
]

/** The bubble of a message that is not a line of the chat yet. `own`: the person, where the service writes who they are over
    their own messages too. */
export function UnsentRow({ item, first, own, service, serviceName, standing, waits, onOpen }: { item: Unsent; first: boolean; own?: { id: string; name: string }; service: string; serviceName: string; standing: Standing | null; waits: boolean; onOpen: (src: string, kind: 'image' | 'video') => void }) {
  const { text, media, quote, forwarded } = item.look
  const bare = media && (media.kind === 'sticker' || media.round) && !text
  const menu = menuOf(item)
  const row = (
    <div className="wa__row uns" data-mine="" data-first={first ? '' : undefined} data-state={item.state} id={`u-${item.key}`}>
      {own && <span className="wa__face">{first && <Picture account={item.account} who={own.id} name={own.name} size="sm" />}</span>}
      <div className="wa__stack">
        <div className={`wa__bubble${bare ? ' wa__bubble--bare' : hasPicture({ media: media ?? null }) ? ' wa__bubble--pic' : ''}`}>
          {own && first && <span className="wa__who" style={{ '--_hue': hueOf(own.id) } as CSSProperties}><span dir="auto">{own.name}</span></span>}
          {forwarded && <span className="wa__forwarded"><Icon icon={Forward} size="sm" />Forwarded</span>}
          {quote && <span className="wa__quote"><strong>{quote.who}</strong><span>{quote.text}</span></span>}
          <Carrying item={item} service={service} onOpen={onOpen} />
          {text ? (
            <div className="wa__said" dir={wayOf(text)} style={{ '--_room': '3.5rem' } as CSSProperties}>
              <p className="wa__text"><Words text={text} service={service} /></p>
              <span className="wa__meta"><OnItsWay item={item} /></span>
            </div>
          ) : <span className="wa__meta"><OnItsWay item={item} /></span>}
        </div>
        <UnsentNote item={item} service={serviceName} standing={standing} waits={waits} onEdit={() => void putBack(item.key)} />
      </div>
    </div>
  )
  return menu.length ? <ContextMenu items={menu}>{row}</ContextMenu> : row
}

/** A story or a status that was not posted, under the search of the chats: one on its way is said on the person's own ring. */
export function UnsentStory({ item, service, standing, onEdit }: { item: Unsent; service: string; standing: Standing | null; onEdit: () => void }) {
  return (
    <div className="uns__story">
      <UnsentNote item={item} service={service} standing={standing} waits={false} onEdit={onEdit} />
      {item.look.text && <span className="uns__story-text">{item.look.text}</span>}
    </div>
  )
}
