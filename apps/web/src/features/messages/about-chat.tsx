/* More about the open chat, beside it: who or what it is, what can be done with it, its group, what was shared in it, who
   is in it. */
import { useState, type ReactNode } from 'react'
import { Archive, ArchiveRestore, BadgeCheck, Ban, BellOff, BellRing, FileText, Heart, ImageIcon, Link2, MessageSquareText, Mic, Pin, PinOff, Play, Star, Trash2, UserMinus, UsersRound } from 'lucide-react'
import { coreGet } from '@/data/core'
import { useRead } from '@/data/read'
import { Button, ContextMenu, Icon, Menu, Select, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { longTime, moment, plural, shortTime } from '@/ui/format'
import { Fact, FactList, Find, Fold, List, Row, Some } from '@/ui/list'
import { Carried, fileUrl, thumbUrl, tinyUrl } from './carried'
import { base, filesOf, isFollowed, isOwn, mayStay, memberName, nameOf, STAYS, staying, type Chat, type ChatChange, type Info, type Line, type Show } from './chat'
import { GroupManage, memberMenu } from './groups'
import { mutedFor, mutedNow, muteEntry } from './mute'
import { ChatFace, Picture } from './picture'
import { useWhole, WholeMore } from './whole'
import { Words } from './words'
import './about.css'

export type Ask = 'clear' | 'delete' | 'block' | 'unblock' | 'unfollow' | 'leave'
const LINK = /https?:\/\/[^\s<>"]+/g
const hostOf = (u: string) => { try { return new URL(u).hostname.replace(/^www\./, '') } catch { return u } }

export function AboutChat({ account, service, serviceName, chat, lines, version, presence, isMe, onShow, onJump, onSet, onAsk, onPerson, onStarred, onThreads }: {
  account: string
  service: string
  serviceName: string
  chat: Chat
  lines: Line[]
  version: number
  presence: string | null
  isMe: (id: string) => boolean
  onShow: Show
  onJump: (l: Line) => void
  onSet: (change: ChatChange) => void
  onAsk: (what: Ask) => void
  /** A member is pressed: the chat with them. */
  onPerson: (id: string) => void
  /** The starred messages of this chat, where the service has them; the threads of a Discord channel. */
  onStarred?: () => void
  onThreads?: () => void
}) {
  const { data: info, again } = useRead<Info>(`linked/${account}/people/${chat.id}`, () => coreGet<Info>(`${base(account)}/people/${encodeURIComponent(chat.id)}`))
  const [who, setWho] = useState('')
  const every = lines.flatMap(filesOf)
  const shown = every.filter((l) => l.media && ['image', 'video', 'gif'].includes(l.media.kind) && !l.deleted).reverse()
  const files = every.filter((l) => l.media?.kind === 'document' && !l.deleted).reverse()
  const spoken = lines.filter((l) => (l.media?.kind === 'voice' || l.media?.round) && !l.deleted).reverse()
  const withLinks = lines.filter((l) => !l.deleted && l.text.match(LINK)).reverse()
  const members = info?.members ?? chat.members ?? []
  const muted = mutedNow(chat.muted_until)
  const media = useWhole(account, chat.id, 'photos', shown), docs = useWhole(account, chat.id, 'files', files), voice = useWhole(account, chat.id, 'voice', spoken), linked = useWhole(account, chat.id, 'links', withLinks)
  const links = linked.lines.flatMap((l) => (l.text.match(LINK) ?? []).map((u) => ({ u, l })))
  const inChat = (l: Line): MenuEntry[] => [{ label: 'Show it in the chat', onSelect: () => onJump(l) }]
  const blocked = info?.blocked ?? chat.extra?.blocked ?? false
  const followed = isFollowed(service, chat)
  const followers = info?.followers ?? chat.extra?.followers
  const group = chat.kind === 'group'
  const about = info?.about ?? chat.about
  const phone = info?.phone ?? (chat.id.endsWith('@s.whatsapp.net') ? `+${chat.id.split('@')[0]}` : null)
  const username = info?.username ?? chat.extra?.username
  // How long its messages stay is said where it may be set, and where it is set.
  const stays = Boolean(STAYS[service]) && chat.kind !== 'secret' && (Boolean(chat.lasting) || mayStay(service, chat, isMe))
  const found = who.trim() ? members.filter((m) => memberName(m).toLocaleLowerCase().includes(who.trim().toLocaleLowerCase())) : members
  return (
    <div className="about">
      <div className="about__who">
        <ChatFace account={account} chat={chat} size="xl" version={version} />
        <strong className="about__name" dir="auto">{nameOf(chat)}{chat.extra?.verified && <Icon icon={BadgeCheck} size="sm" label={`Verified by ${serviceName}`} />}</strong>
        <span className="about__what">{followed ? `Channel${followers != null ? ` · ${plural(followers, 'follower')}` : ''}`
          : group ? `${chat.place ? `${chat.place} community` : 'Group'}${members.length ? ` · ${plural(members.length, 'member')}` : ''}`
          : chat.kind === 'channel' ? (service === 'discord' ? chat.place : `Channel${followers != null ? ` · ${plural(followers, 'follower')}` : ''}`)
          : chat.kind === 'secret' ? 'Secret chat, read in Demido only' : chat.extra?.bot ? 'Bot' : presence ?? (info?.business ? 'Business' : '')}</span>
      </div>
      {/* Pinning and archiving a chat: WhatsApp's and Telegram's (G36). Every service mutes one, for a time or for good. */}
      {chat.kind !== 'secret' && (
        <div className="about__do" data-of={service === 'discord' ? 1 : service === 'whatsapp' && !followed ? 4 : undefined}>
          <Muting service={service} until={chat.muted_until} onSet={(muted_until) => onSet({ muted_until })} />
          {service !== 'discord' && <>
            <Quick icon={chat.pinned ? PinOff : Pin} on={chat.pinned} label={chat.pinned ? 'Unpin' : 'Pin'} onSelect={() => onSet({ pinned: !chat.pinned })} />
            <Quick icon={chat.archived ? ArchiveRestore : Archive} on={chat.archived} label={chat.archived ? 'Unarchive' : 'Archive'} onSelect={() => onSet({ archived: !chat.archived })} />
            {service === 'whatsapp' && !followed && <Quick icon={Heart} on={chat.favourite != null} pressed label="Favourite" onSelect={() => onSet({ favourite: chat.favourite == null })} />}
          </>}
        </div>
      )}
      {about && <p className="about__text" dir="auto"><Words text={about} service="plain" /></p>}
      {((phone || username) && chat.kind !== 'group' || muted || stays) && (
        <FactList>
          {muted && <Fact name="Muted">{chat.extra?.muted_with ? `With its ${chat.extra.muted_with}` : mutedFor(chat.muted_until)}</Fact>}
          {stays && <div className="about__set"><span>Messages disappear</span>{mayStay(service, chat, isMe)
            ? <Select label="Messages disappear" value={String(chat.lasting ?? 0)} options={[...new Set([...STAYS[service]!, chat.lasting ?? 0])].sort((a, b) => a - b).map((s) => ({ value: String(s), label: staying(s) }))} onChange={(v) => onSet({ lasting: Number(v) })} />
            : <span className="d-text-tertiary">{staying(chat.lasting ?? 0)}</span>}</div>}
          {phone && chat.kind !== 'group' && <Fact name="Number"><Tip label="Copy it" side="left"><button type="button" className="about__copy" onClick={() => void copyText(phone)}>{phone}</button></Tip></Fact>}
          {username && chat.kind !== 'group' && <Fact name="Username"><Tip label="Copy it" side="left"><button type="button" className="about__copy" onClick={() => void copyText(username)}>{username.startsWith('@') ? username : `@${username}`}</button></Tip></Fact>}
        </FactList>
      )}
      {group && service !== 'discord' && <GroupManage account={account} service={service} chat={chat} about={info?.about ?? null} members={members} admin={members.some((m) => isMe(m.id)) ? Boolean(members.find((m) => isMe(m.id))!.admin) : null} onChanged={() => void again()} onLeave={() => onAsk('leave')} />}
      {(onStarred || onThreads) && (
        <div className="about__more">
          {onStarred && <Button size="sm" variant="ghost" onClick={onStarred}><Icon icon={Star} size="sm" />Starred messages</Button>}
          {onThreads && <Button size="sm" variant="ghost" onClick={onThreads}><Icon icon={MessageSquareText} size="sm" />Threads</Button>}
        </div>
      )}

      <Fold id="chat.media" title="Photos and videos" icon={ImageIcon} end={media.total ?? (media.lines.length || undefined)}>
        {media.lines.length > 0 && <div className="about__grid"><Some of={media.lines} first={30}>{(l) => {
          const m = l.media!
          const pic = (service === 'telegram' || service === 'discord') && m.preview ? thumbUrl(account, l.chat, l.id) : m.kind === 'image' ? fileUrl(account, l.chat, l.id) : tinyUrl(m.thumb)
          return <ContextMenu key={l.id} items={inChat(l)}><button type="button" title={longTime(l.at)} aria-label={`${m.kind === 'image' ? 'Photo' : 'Video'}, ${longTime(l.at)}`} onClick={() => onShow(fileUrl(account, l.chat, l.id), m.kind === 'image' ? 'image' : 'video')}><Tile src={pic} />{m.kind !== 'image' && <span className="about__plays"><Icon icon={Play} size="sm" /></span>}</button></ContextMenu>
        }}</Some></div>}
        <WholeMore of={media} named="photos and videos" />
      </Fold>
      <Fold id="chat.docs" title="Documents" icon={FileText} end={docs.total ?? (docs.lines.length || undefined)} shut>
        {docs.lines.length > 0 && <div className="about__docs"><Some of={docs.lines} first={30}>{(l) => <Kept key={l.id} line={l} onJump={onJump}><Carried line={l} account={account} service={service} onOpen={onShow} /></Kept>}</Some></div>}
        <WholeMore of={docs} named="documents" />
      </Fold>
      <Fold id="chat.voice" title="Voice messages" icon={Mic} end={voice.total ?? (voice.lines.length || undefined)} shut>
        {voice.lines.length > 0 && <div className="about__docs"><Some of={voice.lines} first={30}>{(l) => <Kept key={l.id} line={l} who onJump={onJump}><Carried line={l} account={account} service={service} onOpen={onShow} /></Kept>}</Some></div>}
        <WholeMore of={voice} named="voice messages" />
      </Fold>
      <Fold id="chat.links" title="Links" icon={Link2} end={links.length || undefined} shut>
        {links.length > 0 && <List label="Links"><Some of={links} first={30}>{({ u, l }, i) => (
          <Row key={`${l.id}-${i}`} name={hostOf(u)} title={l.extra?.link?.url === u && l.extra.link.title ? l.extra.link.title : hostOf(u)} sub={u.replace(/^https?:\/\/(www\.)?/, '')} end={shortTime(l.at)} opens={false} onSelect={() => window.open(u, '_blank', 'noopener')}
            menu={[...inChat(l), { label: 'Copy the link', onSelect: () => void copyText(u) }]} />
        )}</Some></List>}
        <WholeMore of={linked} named="links" />
      </Fold>
      {group && members.length > 0 && (
        <Fold id="chat.members" title="Members" icon={UsersRound} end={members.length}>
          {members.length > 12 && <Find main={false} value={who} onChange={setWho} label="Find a member" />}
          <List label="Members">
            <Some of={found} first={60}>{(m) => (
              <Row key={m.id} name={memberName(m)} title={memberName(m)} lead={<Picture account={account} who={m.id} name={m.name ?? m.id.split('@')[0]!} size="sm" version={version} />} badge={m.admin ? <span className="d-badge d-badge--outline">admin</span> : undefined}
                opens={false} onSelect={() => onPerson(m.id)} menu={service === 'discord' ? undefined : memberMenu(account, chat.id, m, () => void again())} menuLabel={`What to do with ${memberName(m)}`} />
            )}</Some>
          </List>
          {!found.length && <p className="about__none">Nobody here is called that.</p>}
        </Fold>
      )}
      {service !== 'discord' && (
        <div className="about__danger">
          {followed && <Button size="sm" variant="ghost" onClick={() => onAsk('unfollow')}><Icon icon={UserMinus} size="sm" />Unfollow</Button>}
          {isOwn(service, chat) && <Button size="sm" variant="ghost" onClick={() => onAsk('clear')}><Icon icon={Trash2} size="sm" />Clear chat</Button>}
          {chat.kind === 'direct' && !chat.extra?.own && <Button size="sm" variant="ghost" onClick={() => onAsk(blocked ? 'unblock' : 'block')}><Icon icon={Ban} size="sm" /><span className="about__cut">{blocked ? 'Unblock' : 'Block'} {nameOf(chat)}</span></Button>}
          {isOwn(service, chat) && <Button size="sm" variant="ghost" onClick={() => onAsk('delete')}><Icon icon={Trash2} size="sm" />{chat.kind === 'secret' ? 'End the secret chat and delete it' : 'Delete chat'}</Button>}
        </div>
      )}
    </div>
  )
}

/** A small picture; where it did not come, the sign of one. */
function Tile({ src }: { src?: string }) {
  const [failed, setFailed] = useState(false)
  return src && !failed ? <img src={src} alt="" loading="lazy" onError={() => setFailed(true)} /> : <Icon icon={ImageIcon} />
}

/** A file or a voice message in the details: when it came, which leads to it in the chat. */
function Kept({ line: l, who, onJump, children }: { line: Line; who?: boolean; onJump: (l: Line) => void; children: ReactNode }) {
  return <div className="about__kept">{children}<button type="button" className="about__at" title="Show it in the chat" onClick={() => onJump(l)}>{who && `${l.mine ? 'You' : l.from_name || 'Someone'} · `}{moment(l.at)}</button></div>
}

/** Mutes for a time or for good; one that is muted is heard again at once. */
function Muting({ service, until, onSet }: { service: string; until: number; onSet: (until: number) => void }) {
  const entry = muteEntry(service, until, onSet)
  if (entry.kind !== 'more') return <Quick icon={BellRing} on label="Unmute" onSelect={() => onSet(0)} />
  return <Menu items={entry.items} trigger={<button type="button" className="about__quick"><Icon icon={BellOff} /><span>Mute</span></button>} />
}

/** `pressed`: its word stays the same, and it says that it is on. */
const Quick = ({ icon, label, on, pressed, onSelect }: { icon: typeof Pin; label: string; on: boolean; pressed?: boolean; onSelect: () => void }) => (
  <button type="button" className="about__quick" data-on={on ? '' : undefined} aria-pressed={pressed ? on : undefined} onClick={onSelect}><Icon icon={icon} /><span>{label}</span></button>
)
