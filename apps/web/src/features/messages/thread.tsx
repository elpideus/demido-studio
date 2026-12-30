/* A conversation's messages, the oldest first: days, what is new, who wrote, photos sent together as one, where some are
   missing, and at the end what is on its way. It holds how it looks; what is read, and what a press does, is
   conversation.tsx's. */
import { useMemo, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject, type UIEvent } from 'react'
import { ArrowDown, AtSign, FileUp } from 'lucide-react'
import { Glyph, Icon, MenuAt, selectedWithin, type MenuEntry, type MenuPlace } from '@/ui'
import { dayOf, shortCount } from '@/ui/format'
import { carries, visual, type Line, type Show } from './chat'
import { Gap, type GapState } from './gaps'
import { Message, type Does } from './message'
import { waitsFor, type Unsent } from './outbox'
import type { Service } from './services'
import type { Standing } from './standing'
import { UnsentRow } from './unsent'
import { plainWords } from './words'

/** The same functions at every drawing, each doing what the newest of its kind does: what is given to a message does not
    have it drawn again. */
export function useSteady<T extends { [K in keyof T]: (...a: never[]) => unknown }>(now: T): T {
  const at = useRef(now)
  at.current = now
  return useMemo(() => Object.fromEntries(Object.keys(now).map((k) => [k, (...a: never[]) => at.current[k as keyof T](...a)])) as unknown as T, [])
}

/** The things of a list that are read again and again, each the same one for as long as nothing of it changed. */
export function useKept<T>(of: T[], id: (x: T) => string): T[] {
  const was = useRef(new Map<string, { said: string; it: T }>())
  return useMemo(() => {
    const now = new Map<string, { said: string; it: T }>()
    const out = of.map((x) => {
      const key = id(x), old = was.current.get(key), said = JSON.stringify(x)
      const kept = old?.said === said ? old : { said, it: x }
      now.set(key, kept)
      return kept.it
    })
    was.current = now
    return out
  }, [of])
}

const NONE_OPENED: ReadonlySet<string> = new Set()
/** A person who writes again after this long begins anew, where the service draws no bubbles. */
const ANEW_MS = 7 * 60_000

export interface ThreadProps {
  /** Which conversation: another one is another thread. */
  here: string | null
  scroller: RefObject<HTMLDivElement | null>
  onScroll: (e: UIEvent<HTMLDivElement>) => void
  account: string
  svc: Service
  own: string
  lines: Line[]
  onTheirWay: Unsent[]
  unsentHere: Unsent[]
  standing: Standing | null
  group: boolean
  /** Whom the person blocked: what they write among others is folded away. */
  blocked?: Set<string>
  post: boolean
  secret: boolean
  unreadFrom: { id: string; n: number; more?: boolean } | null
  gaps: Record<string, GapState>
  onGap: (l: Line, before: number) => void
  topicOf: (l: Line) => string | undefined
  forMe: (l: Line) => boolean
  nameFor: (id?: string | null) => string
  picked: Map<string, Line> | null
  pictures: number
  thumbs: Record<string, number>
  menuOf: (l: Line, selected: string) => MenuEntry[]
  does: Omit<Does, 'menu'>
  onShow: Show
  notes: ReactNode
  away: boolean
  below: number
  onDown: () => void
  /** How many of the new ones name the person, and to the next of them. */
  named: number
  onNamed: () => void
  dropping: boolean
}

export function Thread(p: ThreadProps) {
  const { account, svc, lines, does, nameFor, picked } = p
  const discord = svc.id === 'discord', telegram = svc.id === 'telegram'
  const byId = useMemo(() => new Map(lines.map((l) => [l.id, l])), [lines])
  const [menu, setMenu] = useState<{ at: MenuPlace | null; items: MenuEntry[]; row: HTMLElement } | null>(null)
  const all = useSteady<Does>({
    ...does,
    menu: (l, at, row) => { const items = p.menuOf(l, selectedWithin(row)); if (items.length) setMenu({ at, items, row }) },
  })

  // Those of blocked people that were asked for after all.
  const [opened, setOpened] = useState<ReadonlySet<string>>(NONE_OPENED)
  const folded = (l: Line) => Boolean(p.blocked?.size && l.from_id && !l.mine && !l.extra?.service && p.blocked.has(l.from_id) && !opened.has(l.id))

  const rows: ReactNode[] = []
  const place = new Map(lines.map((l, i) => [l.id, i]))
  const gapAfter = (l: Line) => {
    if (!l.gap || !p.here) return
    const before = lines[place.get(l.id)! + 1]?.at ?? Date.now()
    rows.push(<Gap key={`gap-${l.id}`} state={p.gaps[`${p.here}#${l.id}`]} before={before} onLoad={() => p.onGap(l, before)} />)
  }
  let day = ''
  const sayDay = (at: number, key: string) => {
    const d = dayOf(at)
    if (d === day) return false
    day = d
    rows.push(<div key={key} className="wa__day"><span>{d}</span></div>)
    return true
  }
  const used = new Set<string>()
  let tabbed = lines.length - 1
  while (tabbed > 0 && (lines[tabbed]!.extra?.service || folded(lines[tabbed]!))) tabbed--
  lines.forEach((l, i) => {
    if (used.has(l.id)) return
    const before = lines[i - 1]
    const newDay = sayDay(l.at, `day-${l.at}`)
    if (p.unreadFrom?.id === l.id) rows.push(<div key="unread" className="wa__unread-sep"><span>{p.unreadFrom.n === 1 ? '1 new message' : `${shortCount(p.unreadFrom.n)}${p.unreadFrom.more ? '+' : ''} new messages`}</span></div>)
    if (l.extra?.service) {
      if (l.text) rows.push(<div key={l.id} id={`m-${l.id}`} className="wa__service"><span dir="auto">{l.text}</span></div>)
      gapAfter(l)
      return
    }
    if (folded(l)) {
      // One line for all that stand together. A new day, a gap and what is new still show between them.
      const run = [l]
      for (let j = i + 1; j < lines.length && folded(lines[j]!) && !lines[j - 1]!.gap && dayOf(lines[j]!.at) === day && p.unreadFrom?.id !== lines[j]!.id; j++) run.push(lines[j]!)
      run.forEach((x) => used.add(x.id))
      rows.push(
        <div key={l.id} className="wa__service" data-with={run.map((x) => x.id).join(' ')}>
          <button type="button" className="wa__folded" onClick={() => setOpened((was) => new Set([...was, ...run.map((x) => x.id)]))}>{run.length === 1 ? 'A message from someone you blocked' : `${run.length} messages from people you blocked`}<span>Show</span></button>
        </div>,
      )
      gapAfter(run[run.length - 1]!)
      return
    }
    // An album: Telegram says which; WhatsApp's are four or more sent one after the other.
    let album: Line[] = []
    if (visual(l)) {
      const same = (x: Line) => visual(x) && x.from_id === l.from_id && x.mine === l.mine && (l.extra?.album ? x.extra?.album === l.extra.album : !telegram && x.at - l.at < 120_000 && !x.quote)
      let j = i
      while (j < lines.length && same(lines[j]!) && (j === i || !lines[j - 1]!.gap) && (j === i || !lines[j - 1]!.text || telegram)) j++
      album = lines.slice(i, j)
      if (album.length < (telegram ? 2 : 4)) album = []
      album.forEach((a) => used.add(a.id))
    }
    const last = album.length ? album[album.length - 1]! : l
    const first = !before || newDay || before.from_id !== l.from_id || before.mine !== l.mine || !!before.extra?.service || p.unreadFrom?.id === l.id || (discord && (l.at - before.at > ANEW_MS || !!l.quote))
    const quoted = l.quote ? byId.get(l.quote.id) : undefined
    rows.push(
      <Message key={l.id} line={l} album={album.length ? album : NO_LINES} account={account} service={svc.id} own={discord ? p.own : undefined} first={first} named={discord || (p.group && !l.mine)}
        quoteWho={l.quote ? (quoted?.mine ? 'You' : quoted?.from_name || nameFor(l.quote.from_id)) : undefined}
        quoteText={l.quote ? (quoted ? plainWords(quoted.text, svc.id, nameFor) || (quoted.media ? carries(quoted.media) : '') : l.quote.text) : undefined}
        topic={p.topicOf(l)} post={p.post} secret={p.secret} forMe={p.forMe(l)} picking={picked !== null} picked={picked?.has(l.id) ?? false} pictures={p.pictures}
        thumbs={album.length ? album.reduce((n, a) => n + (p.thumbs[a.id] ?? 0), 0) : p.thumbs[l.id] ?? 0} tab={tabbed >= i && tabbed < i + (album.length || 1)} nameFor={nameFor} does={all} />,
    )
    gapAfter(last)
  })
  // What is on its way, and what did not go: after everything else, in the order it was written.
  const newest = lines[lines.length - 1]
  p.onTheirWay.forEach((i, n) => {
    if (!(newest && i.at < newest.at)) sayDay(i.at, `day-${i.key}`)
    const first = n === 0 && !newest?.mine
    rows.push(<UnsentRow key={i.key} item={i} first={first} own={discord ? { name: p.own, id: lines.find((l) => l.mine)?.from_id ?? 'me' } : undefined} service={svc.id} serviceName={svc.name} standing={p.standing} waits={Boolean(waitsFor(i, p.unsentHere))} nameFor={nameFor} onOpen={p.onShow} />)
  })

  // Up and down go from message to message, once the keyboard is on one.
  const walk = (e: KeyboardEvent<HTMLDivElement>) => {
    const row = (e.target as Element).closest<HTMLElement>('.wa__row')
    const box = () => e.currentTarget.closest('.scr__main')?.querySelector<HTMLElement>('.d-composer__input')
    // Escape goes back to writing, once there is nothing over the chat for it to close.
    if (row && e.key === 'Escape' && !e.defaultPrevented && !picked && !row.closest('.scr[data-details="over"]')) { e.preventDefault(); box()?.focus(); return }
    if (!row || e.defaultPrevented || !['ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key) || (e.target as Element).closest('input, textarea, audio, video')) return
    const every = [...e.currentTarget.querySelectorAll<HTMLElement>('.wa__row')]
    const at = every.indexOf(row)
    const to = e.key === 'Home' ? 0 : e.key === 'End' ? every.length - 1 : at + (e.key === 'ArrowUp' ? -1 : 1)
    e.preventDefault()
    if (to >= every.length) { box()?.focus(); return }
    every[Math.max(0, to)]?.focus({ preventScroll: true })
    every[Math.max(0, to)]?.scrollIntoView({ block: 'nearest' })
  }

  return (
    <div className="wa__view">
      <div className="wa__thread" ref={p.scroller} onScroll={p.onScroll} data-picking={picked ? '' : undefined} data-look={discord ? 'plain' : 'bubbles'} data-faces={discord || p.group ? '' : undefined}>
        <div className="wa__col" onKeyDown={walk}>
          {p.notes}
          {rows}
        </div>
      </div>
      {p.named > 0 && (
        <button type="button" className="wa__down wa__down--named" data-alone={p.away ? undefined : ''} aria-label={p.named === 1 ? 'To the message that names you' : `To the messages that name you: ${p.named}`} onClick={p.onNamed}>
          <Icon icon={AtSign} />{p.named > 1 && <span className="d-unread" aria-hidden="true">{shortCount(p.named)}</span>}
        </button>
      )}
      {p.away && (
        <button type="button" className="wa__down" aria-label={p.below ? `To the newest: ${p.below} new` : 'To the newest'} onClick={p.onDown}>
          <Icon icon={ArrowDown} />{p.below > 0 && <span className="d-unread" aria-hidden="true">{shortCount(p.below)}</span>}
        </button>
      )}
      {p.dropping && <div className="wa__drop" aria-hidden="true"><Icon icon={FileUp} size="xl" /><strong>Let go to add the files</strong><span>They wait above the message box until you send them.</span></div>}
      <MenuAt at={menu?.at ?? null} items={menu?.items ?? NO_ITEMS} onClose={() => { menu?.row.focus({ preventScroll: true }); setMenu((m) => m && { ...m, at: null }) }} />
    </div>
  )
}
const NO_LINES: Line[] = []
const NO_ITEMS: MenuEntry[] = []

/** What is said before the first message. */
export const Note = ({ busy, children }: { busy?: boolean; children: ReactNode }) => <p className="wa__note">{busy && <Glyph name="task-running" busy />}{children}</p>
