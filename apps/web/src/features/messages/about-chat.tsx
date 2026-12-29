/* More about the open chat, beside it: who or what it is, what can be done with it, its group, what was shared in it, who
   is in it. */
import { useState } from 'react'
import { Archive, ArchiveRestore, BadgeCheck, Ban, BellOff, BellRing, FileText, ImageIcon, Link2, Pin, PinOff, Play, Trash2, UserMinus, UsersRound } from 'lucide-react'
import { coreGet } from '@/data/core'
import { useRead } from '@/data/read'
import { Button, Icon, Tip } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { plural, shortTime } from '@/ui/format'
import { Fact, FactList, Find, Fold, List, Row, Some } from '@/ui/list'
import { Carried, fileUrl, thumbUrl, tinyUrl } from './carried'
import { base, isFollowed, isOwn, memberName, nameOf, type Chat, type Info, type Line, type Show } from './chat'
import { GroupManage, memberMenu } from './groups'
import { ChatFace, Picture } from './picture'
import { whole } from './when'
import { Words } from './words'
import './about.css'

export type Ask = 'clear' | 'delete' | 'block' | 'unblock' | 'unfollow'
const LINK = /https?:\/\/[^\s<>"]+/g
const hostOf = (u: string) => { try { return new URL(u).hostname.replace(/^www\./, '') } catch { return u } }

export function AboutChat({ account, service, serviceName, chat, lines, version, presence, onShow, onJump, onSet, onAsk, onLeft, onPerson }: {
  account: string
  service: string
  serviceName: string
  chat: Chat
  lines: Line[]
  version: number
  presence: string | null
  onShow: Show
  onJump: (l: Line) => void
  onSet: (change: { pinned?: boolean; archived?: boolean; muted?: boolean }) => void
  onAsk: (what: Ask) => void
  onLeft: () => void
  /** A member is pressed: the chat with them. */
  onPerson: (id: string) => void
}) {
  const { data: info, again } = useRead<Info>(`linked/${account}/people/${chat.id}`, () => coreGet<Info>(`${base(account)}/people/${encodeURIComponent(chat.id)}`))
  const [who, setWho] = useState('')
  const media = lines.filter((l) => l.media && ['image', 'video', 'gif'].includes(l.media.kind) && !l.deleted).reverse()
  const docs = lines.filter((l) => l.media?.kind === 'document' && !l.deleted).reverse()
  const links = lines.flatMap((l) => (l.text.match(LINK) ?? []).map((u) => ({ u, l }))).reverse()
  const members = info?.members ?? chat.members ?? []
  const muted = chat.muted_until !== 0
  const blocked = info?.blocked ?? chat.extra?.blocked ?? false
  const followed = isFollowed(service, chat)
  const followers = info?.followers ?? chat.extra?.followers
  const group = chat.kind === 'group'
  const about = info?.about ?? chat.about
  const phone = info?.phone ?? (chat.id.endsWith('@s.whatsapp.net') ? `+${chat.id.split('@')[0]}` : null)
  const username = info?.username ?? chat.extra?.username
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
      {/* Muting, pinning and archiving a chat, its group, clearing, blocking: WhatsApp's and Telegram's (G36). */}
      {service !== 'discord' && chat.kind !== 'secret' && (
        <div className="about__do">
          <Quick icon={muted ? BellRing : BellOff} on={muted} label={muted ? 'Unmute' : 'Mute'} onSelect={() => onSet({ muted: !muted })} />
          <Quick icon={chat.pinned ? PinOff : Pin} on={chat.pinned} label={chat.pinned ? 'Unpin' : 'Pin'} onSelect={() => onSet({ pinned: !chat.pinned })} />
          <Quick icon={chat.archived ? ArchiveRestore : Archive} on={chat.archived} label={chat.archived ? 'Unarchive' : 'Archive'} onSelect={() => onSet({ archived: !chat.archived })} />
        </div>
      )}
      {about && <p className="about__text" dir="auto"><Words text={about} service="plain" /></p>}
      {(phone || username) && chat.kind !== 'group' && (
        <FactList>
          {phone && <Fact name="Number"><Tip label="Copy it" side="left"><button type="button" className="about__copy" onClick={() => void copyText(phone)}>{phone}</button></Tip></Fact>}
          {username && <Fact name="Username"><Tip label="Copy it" side="left"><button type="button" className="about__copy" onClick={() => void copyText(username)}>{username.startsWith('@') ? username : `@${username}`}</button></Tip></Fact>}
        </FactList>
      )}
      {group && service !== 'discord' && <GroupManage account={account} chat={chat.id} name={chat.name} about={about ?? null} members={members} onChanged={() => void again()} onLeft={onLeft} />}

      <Fold id="chat.media" title="Photos and videos" icon={ImageIcon} end={media.length || undefined}>
        {media.length ? <div className="about__grid"><Some of={media} first={30}>{(l) => {
          const m = l.media!
          const pic = (service === 'telegram' || service === 'discord') && m.preview ? thumbUrl(account, l.chat, l.id) : m.kind === 'image' ? fileUrl(account, l.chat, l.id) : tinyUrl(m.thumb)
          return <button key={l.id} type="button" title={whole(l.at)} aria-label={`${m.kind === 'image' ? 'Photo' : 'Video'}, ${whole(l.at)}`} onClick={() => onShow(fileUrl(account, l.chat, l.id), m.kind === 'image' ? 'image' : 'video')}><Tile src={pic} />{m.kind !== 'image' && <span className="about__plays"><Icon icon={Play} size="sm" /></span>}</button>
        }}</Some></div> : <p className="about__none">None among the messages shown here.</p>}
      </Fold>
      <Fold id="chat.docs" title="Documents" icon={FileText} end={docs.length || undefined} shut>
        {docs.length ? <div className="about__docs"><Some of={docs} first={30}>{(l) => <Carried key={l.id} line={l} account={account} service={service} onOpen={onShow} />}</Some></div> : <p className="about__none">None among the messages shown here.</p>}
      </Fold>
      <Fold id="chat.links" title="Links" icon={Link2} end={links.length || undefined} shut>
        {links.length ? <List label="Links"><Some of={links} first={30}>{({ u, l }, i) => (
          <Row key={`${l.id}-${i}`} name={hostOf(u)} title={l.extra?.link?.url === u && l.extra.link.title ? l.extra.link.title : hostOf(u)} sub={u.replace(/^https?:\/\/(www\.)?/, '')} end={shortTime(l.at)} opens={false} onSelect={() => window.open(u, '_blank', 'noopener')}
            menu={[{ label: 'Show it in the chat', onSelect: () => onJump(l) }, { label: 'Copy the link', onSelect: () => void copyText(u) }]} />
        )}</Some></List> : <p className="about__none">None among the messages shown here.</p>}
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

const Quick = ({ icon, label, on, onSelect }: { icon: typeof Pin; label: string; on: boolean; onSelect: () => void }) => (
  <button type="button" className="about__quick" data-on={on ? '' : undefined} onClick={onSelect}><Icon icon={icon} /><span>{label}</span></button>
)
