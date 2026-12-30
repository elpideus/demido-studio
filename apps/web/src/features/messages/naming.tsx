/* Naming somebody in what is written (DECISIONS G65): "@" and a few letters bring those of the chat who fit, as the
   services' own apps do, by the arrows and Enter or by a press. On Discord "#" does it for the server's channels and ":"
   for its own emoji. Who is picked is kept beside the words (marks.ts), and only they are named. */
import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject, type SyntheticEvent } from 'react'
import { AtSign, UsersRound } from 'lucide-react'
import { coreGet } from '@/data/core'
import { Icon } from '@/ui'
import { channelSign } from './list'
import { chatPath, type Chat } from './chat'
import { naming, pickOf, type Pick } from './marks'
import { Picture } from './picture'
import type { ServerEmoji } from './servers'
import { OwnEmoji } from './words'
import './naming.css'

interface Somebody { id: string; name: string; username?: string | null; kind: 'person' | 'role' | 'everyone' }
type Found = { pick: Omit<Pick, 'at'>; sign: string; name: string; under?: string | null; face: ReactNode; /** What stands in the box, where that is no pick. */ words?: string }

const letters = (s: string) => s.toLocaleLowerCase()
/** Those that begin with what was typed first, then those that have it in them. */
function fitting<T extends { name: string }>(all: T[], q: string, most = 8): T[] {
  const what = letters(q), first = all.filter((x) => letters(x.name).startsWith(what))
  return [...first, ...all.filter((x) => !first.includes(x) && letters(x.name).includes(what))].slice(0, most)
}

export interface Naming {
  /** The list over the box, while a name is begun. */
  list: ReactNode
  /** What the box is told of: words that changed, and the caret that moved. */
  look: (e: SyntheticEvent<HTMLTextAreaElement>) => void
  /** Whether the list took a key. */
  key: (e: KeyboardEvent<HTMLTextAreaElement>) => boolean
  /** The box says that it has a list, and which of it is ready. */
  aria: { 'aria-autocomplete': 'list' | undefined; 'aria-controls': string | undefined; 'aria-activedescendant': string | undefined }
}

/** `people`: whether somebody can be named here. `channels` and `emoji`: those of the Discord server the chat is of. */
export function useNaming({ account, chat, topic, people, among, byUsername, channels, emoji, picks, onPick }: {
  account: string
  chat: string
  topic?: string | null
  people: boolean
  /** Those who can be named, where the core knows no chat to ask about. */
  among?: { id: string; name: string }[]
  /** The service names somebody by their username, where they have one (Telegram). */
  byUsername?: boolean
  channels?: Chat[]
  emoji?: ServerEmoji[]
  picks: Pick[]
  /** Puts `words` where a name was begun, from `from` to the caret; `pick`: who they stand for. */
  onPick: (words: string, from: number, pick: Pick | null) => void
}, box: RefObject<HTMLTextAreaElement | null>): Naming {
  const id = useId()
  const [begun, setBegun] = useState<{ sign: string; from: number; q: string } | null>(null)
  const [at, setAt] = useState(0)
  /** Those the core gave for what was typed. Until the next answer the last one stays, as far as it fits. */
  const [given, setGiven] = useState<{ q: string; people: Somebody[] } | null>(null)
  /** Where a list was left with Escape: it stays away until another name is begun. */
  const left = useRef<number | null>(null)
  const signs = `${people ? '@' : ''}${channels?.length ? '#' : ''}${emoji?.length ? ':' : ''}`
  const here = `${account}/${chat}/${topic ?? ''}`
  useEffect(() => { setBegun(null); setGiven(null); left.current = null }, [here])

  const asked = begun?.sign === '@' ? begun.q : null
  useEffect(() => {
    if (asked === null || among) return
    let gone = false
    const ask = () => void coreGet<Somebody[]>(`${chatPath(account, chat)}/people?${new URLSearchParams({ q: asked, ...(topic ? { topic } : {}) })}`).then((people) => { if (!gone) setGiven({ q: asked, people }) }, () => { if (!gone) setGiven({ q: asked, people: [] }) })
    // At once for the "@" alone, then when the hand rests: some services are asked for each.
    const t = setTimeout(ask, asked ? 180 : 0)
    return () => { gone = true; clearTimeout(t) }
  }, [asked, here])

  let found: Found[] = []
  if (begun?.sign === '@') {
    const all: Somebody[] = among?.map((p) => ({ ...p, kind: 'person' })) ?? given?.people ?? []
    const fit = !among && given?.q === begun.q ? all : all.filter((p) => letters(`${p.name} ${p.username ?? ''}`).includes(letters(begun.q)))
    found = fit.slice(0, 8).map((p) => ({
      sign: '@', name: p.name, pick: { id: p.id, kind: p.kind },
      under: p.kind === 'everyone' ? 'Everyone here is told' : p.kind === 'role' ? 'Everyone with this role is told' : p.username ? `@${p.username.replace(/^@/, '')}` : null,
      // Telegram names somebody by their username, where they have one: that is what stands in the message.
      words: p.kind === 'person' && p.username && byUsername ? `@${p.username.replace(/^@/, '')}` : undefined,
      face: p.kind === 'person' ? <Picture account={account} who={p.id} name={p.name} size="sm" /> : <span className="nam__sign"><Icon icon={p.kind === 'role' ? AtSign : UsersRound} size="sm" /></span>,
    }))
  } else if (begun?.sign === '#') {
    found = fitting((channels ?? []).filter((c) => !c.extra?.hidden).map((c) => ({ c, name: c.name.replace(/^#/, '') })), begun.q).map(({ c, name }) => ({ sign: '#', name, pick: { id: c.id, kind: 'channel' }, face: <span className="nam__sign"><Icon icon={channelSign(c)} size="sm" /></span> }))
  } else if (begun?.sign === ':') {
    found = fitting((emoji ?? []).filter((e) => e.usable), begun.q).map((e) => ({ sign: ':', name: e.name, pick: { id: e.id, kind: 'emoji', ...(e.moving ? { moving: true } : {}) }, face: <span className="nam__sign"><OwnEmoji id={e.id} name={e.name} moving={e.moving} /></span> }))
  }
  const ready = Math.min(at, found.length - 1)
  const open = found.length > 0
  const choose = (f: Found) => {
    if (!begun) return
    const pick = f.words ? null : pickOf(picks, f.sign, f.name, f.pick)
    setBegun(null)
    onPick(`${f.words ?? pick!.at} `, begun.from, pick)
    box.current?.focus()
  }
  // The one that is ready is in view.
  useEffect(() => { if (open) box.current?.ownerDocument.getElementById(`${id}-${ready}`)?.scrollIntoView?.({ block: 'nearest' }) }, [ready, open])

  return {
    list: open && (
      <div className="d-menu nam" id={id} role="listbox" aria-label={begun!.sign === '#' ? 'Channels' : begun!.sign === ':' ? 'Emoji of this server' : 'People to mention'}>
        {found.map((f, i) => (
          // The box keeps the keyboard: a press on the list does not take it.
          <button key={`${f.pick.kind}-${f.pick.id}`} type="button" id={`${id}-${i}`} role="option" aria-selected={i === ready} tabIndex={-1} className="nam__one" onPointerDown={(e) => e.preventDefault()} onPointerMove={i === ready ? undefined : () => setAt(i)} onClick={() => choose(f)}>
            {f.face}<span className="nam__name" dir="auto">{f.sign === ':' ? `:${f.name}:` : f.name}</span>{f.under && <span className="nam__under">{f.under}</span>}
          </button>
        ))}
      </div>
    ),
    look: (e) => {
      const el = e.currentTarget
      const now = signs && el.selectionStart === el.selectionEnd ? naming(el.value, el.selectionStart, signs) : null
      if (!now) left.current = null
      const next = now && left.current !== now.from ? now : null
      setBegun((was) => (was && next && was.sign === next.sign && was.from === next.from && was.q === next.q ? was : next))
      if (next?.q !== begun?.q || next?.from !== begun?.from) setAt(0)
    },
    key: (e) => {
      if (!open || e.nativeEvent.isComposing) return false
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') setAt((ready + (e.key === 'ArrowDown' ? 1 : -1) + found.length) % found.length)
      else if ((e.key === 'Enter' && !e.shiftKey && !e.ctrlKey && !e.metaKey) || (e.key === 'Tab' && !e.shiftKey)) choose(found[ready]!)
      else if (e.key === 'Escape') { left.current = begun!.from; setBegun(null) } else return false
      e.preventDefault()
      return true
    },
    aria: { 'aria-autocomplete': signs ? 'list' : undefined, 'aria-controls': open ? id : undefined, 'aria-activedescendant': open ? `${id}-${ready}` : undefined },
  }
}
