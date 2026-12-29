/* One message of a conversation, as its service shows it: who wrote it, what it answers, what it carries and says, what
   others made of it, when, and how far it got. It is drawn again only when something of it changed, so that a long
   conversation stays quick while the person types or somebody else is typing. */
import { memo, useState, type CSSProperties, type KeyboardEvent, type MouseEvent } from 'react'
import { Check, ChevronDown, Eye, Forward, MessageCircle, Pin, Reply, Smile, Star, Timer } from 'lucide-react'
import { cx, Icon, Tip } from '@/ui'
import { ReactionButton } from '@/ui/emoji'
import { shortCount } from '@/ui/format'
import { Album, Carried, fileUrl, LinkCard, thumbUrl, type Carrier } from './carried'
import { hasPicture, wayOf, type BotButton, type Line, type Show } from './chat'
import { ownFile } from './outbox'
import { hueOf, Picture, Ticks } from './picture'
import { clock, whole } from './when'
import { ReactionFace, Words } from './words'

/** What a message can ask for. The same functions at every drawing (`useSteady`). */
export interface Does {
  /** Everything that can be done with it, at a point of the window. */
  menu: (l: Line, at: { x: number; y: number }, row: HTMLElement, keyed?: boolean) => void
  react: (l: Line, emoji: string) => void
  reply: (l: Line) => void
  jump: (id: string) => void
  press: (l: Line, b: BotButton) => void
  comments: (l: Line) => void
  vote: (l: Line, options: string[]) => Promise<void>
  show: Show
  /** Chosen, or not any more, where several are being chosen; `through`: all from the last one to this. */
  pick: (l: Line, through: boolean) => void
}

const lives = (s: number) => (s < 60 ? `${s}s` : s < 3600 ? `${Math.round(s / 60)}m` : s < 86400 ? `${Math.round(s / 3600)}h` : `${Math.round(s / 86400)}d`)
/** What the core kept of a message before it kept files. */
const OLD = /^\[(a picture|a video|a voice message|a file|a sticker|a picture or a file)\]$/

export interface MessageProps {
  line: Line
  /** Photos and videos sent together, this one first. */
  album: Line[]
  account: string
  service: string
  /** The person's own name, where the service writes it over their own messages too. */
  own?: string
  /** The first of several by one person. */
  first: boolean
  /** Shown with who wrote it: in a group. */
  named: boolean
  quoteWho?: string
  quoteText?: string
  topic?: string
  /** A WhatsApp channel's post: not answered, and its reactions are counts. */
  post?: boolean
  secret?: boolean
  /** It names the person. */
  forMe?: boolean
  picking: boolean
  picked: boolean
  /** Goes up when a picture of theirs, or a small picture in it, changed. */
  pictures: number
  thumbs: number
  /** The one the Tab key comes to. */
  tab: boolean
  nameFor: (id?: string | null) => string
  does: Does
}

export const Message = memo(function Message({ line: l, album, account, service, own, first, named, quoteWho, quoteText, topic, post, secret, forMe, picking, picked, pictures, tab, nameFor, does }: MessageProps) {
  // The buttons over a message are made when somebody comes to it, and stay: a menu opened from one must not lose it.
  const [near, setNear] = useState(false)
  const last = album.length ? album[album.length - 1]! : l
  const caption = album.length ? album.find((a) => a.text) : l
  const extra = l.extra ?? {}
  const bare = (l.media?.kind === 'sticker' && !l.text) || l.media?.round
  const who = l.mine && own ? own : l.from_name || nameFor(l.from_id)
  const show: Show = (src, kind) => does.show(src.startsWith('blob:') ? fileUrl(account, l.chat, l.id) : src, kind)
  const yours = l.reactions.find((r) => r.mine)?.emoji
  const wasFile = !l.media && OLD.test(l.text)
  const openMenu = (e: MouseEvent<HTMLElement>) => {
    e.preventDefault()
    const row = e.currentTarget.closest<HTMLElement>('.wa__row')!
    // From the keyboard the press has no place of its own: the message's is taken.
    const box = (e.type === 'contextmenu' ? row.querySelector('.wa__bubble')! : e.currentTarget).getBoundingClientRect()
    const there = e.type === 'contextmenu' && (e.clientX || e.clientY)
    does.menu(l, there ? { x: e.clientX, y: e.clientY } : { x: box.left, y: box.bottom + 4 }, row, !there && (e.type === 'contextmenu' || !e.detail))
  }
  const press = (e: KeyboardEvent<HTMLElement>) => {
    if (e.target !== e.currentTarget || (e.key !== 'Enter' && e.key !== ' ')) return
    e.preventDefault()
    if (picking) { does.pick(l, e.shiftKey); return }
    const box = e.currentTarget.querySelector('.wa__bubble')!.getBoundingClientRect()
    does.menu(l, { x: box.left, y: box.bottom + 4 }, e.currentTarget, true)
  }
  // The time stands after the last words where it fits there, as in the services' own apps: the words leave it room.
  const said = l.deleted || (!wasFile && Boolean(caption?.text) && !extra.link && !topic && !extra.author)
  // Discord tells nobody who read what.
  const ticks = last.mine && !l.deleted && service !== 'discord' && last.state
  const room = 2.5 + (ticks ? 1 : 0) + (last.edited ? 2.6 : 0) + (last.pinned ? 1.1 : 0) + (last.starred ? 1.1 : 0) + (extra.views != null ? 3 : 0) + (extra.ttl ? 2.4 : 0)
  const meta = (
    <span className="wa__meta" title={whole(last.at)} data-plain={last.pinned || last.starred || extra.views != null || extra.author || topic || extra.ttl || (last.edited && !last.deleted) || ticks ? undefined : ''}>
      {last.pinned && <Icon icon={Pin} size="sm" label="Pinned" />}
      {last.starred && <Icon icon={Star} size="sm" label="Starred" />}
      {extra.views != null && <span className="wa__views"><Icon icon={Eye} size="sm" label="Seen by" />{shortCount(extra.views)}</span>}
      {extra.author && <span>{extra.author}</span>}
      {topic && <span className="wa__topic-tag">{topic}</span>}
      {extra.ttl ? <span className="wa__views" title={extra.expires ? 'Disappears soon' : `Disappears ${extra.ttl} seconds after it is seen`}><Icon icon={Timer} size="sm" />{lives(extra.ttl)}</span> : null}
      {last.edited && !last.deleted && <span>Edited</span>}
      <time>{clock(last.at)}</time>{ticks && <Ticks state={last.state} />}
    </span>
  )
  return (
    <div className="wa__row" id={`m-${l.id}`} data-mine={l.mine ? '' : undefined} data-first={first ? '' : undefined} data-for-me={forMe ? '' : undefined} data-picked={picked ? '' : undefined} data-under={l.reactions.length || extra.counts?.length ? '' : undefined}
      tabIndex={tab ? 0 : -1} aria-label={picking ? `${picked ? 'Chosen' : 'Not chosen'}: ${l.mine ? 'You' : who}` : undefined}
      onPointerEnter={near ? undefined : () => setNear(true)} onFocus={near ? undefined : () => setNear(true)}
      onContextMenu={openMenu} onKeyDown={press} onClick={picking ? (e) => does.pick(l, e.shiftKey) : undefined}>
      {picking && <span className="wa__pick" aria-hidden="true">{picked && <Icon icon={Check} size="sm" />}</span>}
      {named && (first ? <span className="wa__face"><Picture account={account} who={l.from_id} name={who} size="sm" version={pictures} /></span> : <span className="wa__face"><time className="wa__when">{clock(last.at)}</time></span>)}
      <div className="wa__stack">
        {/* Over the messages, not in them, where the service draws no bubbles. */}
        <div className={cx('wa__bubble', bare && 'wa__bubble--bare', (album.length > 0 || hasPicture(l)) && 'wa__bubble--pic')}>
          {first && named && <span className="wa__who" style={{ '--_hue': hueOf(l.from_id) } as CSSProperties}><span dir="auto">{who}</span><time className="wa__when">{clock(l.at)}</time></span>}
          {l.forwarded && <span className="wa__forwarded"><Icon icon={Forward} size="sm" />Forwarded</span>}
          {l.quote && (
            <button type="button" className="wa__quote" onClick={() => does.jump(l.quote!.id)}>
              <strong dir="auto">{quoteWho}</strong>
              <span dir="auto">{quoteText}</span>
            </button>
          )}
          {l.deleted ? <div className="wa__said" style={{ '--_room': `${room}rem` } as CSSProperties}><p className="wa__text wa__deleted">{l.mine ? 'You deleted this message.' : 'This message was deleted.'}</p>{meta}</div> : (
            <>
              {album.length ? <Album lines={album as Carrier[]} account={account} service={service} onOpen={show} /> : <Carried line={l} account={account} service={service} local={ownFile(account, l.chat, l.id)} onOpen={show} onVote={(options) => does.vote(l, options)} />}
              {wasFile
                ? <p className="wa__deleted">{l.text.slice(1, -1).replace(/^a /, 'A ')}, kept before Demido kept files: open it on your phone.</p>
                : caption?.text && (
                  <div className="wa__said" dir={wayOf(caption.text)} style={{ '--_room': `${room}rem` } as CSSProperties}>
                    <p className="wa__text"><Words text={caption.text} entities={caption.extra?.entities} mentions={caption.extra?.mentions} nameFor={nameFor} service={service} /></p>
                    {said && meta}
                  </div>
                )}
              {extra.link && <LinkCard link={extra.link} picture={service === 'telegram' && extra.link.photo ? thumbUrl(account, l.chat, l.id) : undefined} />}
            </>
          )}
          {!said && meta}
          {near && !l.deleted && !picking && (
            <span className="wa__actions">
              {!secret && <ReactionButton align={l.mine ? 'end' : 'start'} trigger={<Icon icon={Smile} size="sm" />} chosen={yours} onPick={(e) => does.react(l, e)} />}
              {!post && <Tip label="Reply"><button type="button" className="wa__action" aria-label="Reply" onClick={() => does.reply(l)}><Icon icon={Reply} size="sm" /></button></Tip>}
              <button type="button" className="wa__action" aria-label="More" aria-haspopup="menu" onClick={openMenu}><Icon icon={ChevronDown} size="sm" /></button>
            </span>
          )}
        </div>
        {extra.buttons && extra.buttons.length > 0 && !l.deleted && (
          <div className="wa__buttons">
            {extra.buttons.map((row, r) => <div key={r} className="wa__buttons-row">{row.map((b, k) => <button key={k} type="button" className="wa__button" disabled={b.kind === 'disabled'} onClick={() => does.press(l, b)}>{b.text}{b.kind === 'url' && ' ↗'}</button>)}</div>)}
          </div>
        )}
        {/* A server's own emoji (":name:") cannot be sent from here. */}
        <Reactions line={l} nameFor={nameFor} onReact={(e) => { if (!e.startsWith(':')) does.react(l, e) }} />
        {service === 'telegram' && extra.comments && (
          <button type="button" className="wa__comments-open" onClick={() => does.comments(l)}>
            <Icon icon={MessageCircle} size="sm" />{extra.comments.count ? `${shortCount(extra.comments.count)} ${extra.comments.count === 1 ? 'comment' : 'comments'}` : 'Leave a comment'}
          </button>
        )}
      </div>
    </div>
  )
})

/** What others thought of it: each emoji once, with how many, and who under the pointer. */
function Reactions({ line: l, nameFor, onReact }: { line: Line; nameFor: (id?: string | null) => string; onReact: (emoji: string) => void }) {
  const counts = l.extra?.counts
  // A channel's are counts, the person's own among them (G38).
  const all = counts
    ? [...counts, ...l.reactions.filter((r) => r.mine && !counts.some((c) => c.emoji === r.emoji)).map((r) => ({ emoji: r.emoji, count: 1 }))]
        .map((c) => { const mine = l.reactions.some((r) => r.mine && r.emoji === c.emoji); return { ...c, mine, said: `${c.count} ${c.count === 1 ? 'reaction' : 'reactions'}${mine ? ', yours among them' : ''}`, always: true } })
    : [...new Set(l.reactions.map((r) => r.emoji))].map((emoji) => { const by = l.reactions.filter((r) => r.emoji === emoji); return { emoji, count: by.length, mine: by.some((r) => r.mine), said: by.map((r) => (r.mine ? 'You' : r.from_name || nameFor(r.from_id))).join(', '), always: false } })
  if (!all.length) return null
  return (
    <div className="wa__reactions">
      {all.map((c) => (
        <Tip key={c.emoji} label={c.said}>
          <button type="button" className="wa__reaction" data-mine={c.mine ? '' : undefined} onClick={() => onReact(c.emoji)}><ReactionFace emoji={c.emoji} />{(c.always || c.count > 1) && <span>{shortCount(c.count)}</span>}</button>
        </Tip>
      ))}
    </div>
  )
}
