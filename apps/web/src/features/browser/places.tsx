/* What stands at the left: the browsers there are (the person's own, one for each set of sign-ins, and each session's), and
   their bookmarks. The tabs of the one that is shown are over its page; a search here finds those of all of them. */
import { useState } from 'react'
import { Copy, Download, EyeOff, ExternalLink, Globe, History, KeyRound, MessageSquare, PenLine, Plus, SearchX, Star, StarOff, UserRound, X } from 'lucide-react'
import { coreSend } from '@/data/core'
import { colourOf, isPerson, nameOf, PERSON, readGroups, useBrowser, type Group as Tabs, type TabFacts } from '@/data/browser'
import { answers } from '@/data/find'
import { useReal } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Skeleton, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { plural } from '@/ui/format'
import { Group, List, Place, Row, Some } from '@/ui/list'
import { visitMenu } from './history'
import { found, mark, named, renameBookmark, useKept, wasClosed, type Bookmark } from './kept'
import { blank, host, nameOfTab, readable } from './words'

export type View = 'pages' | 'history' | 'downloads' | 'program'
/** What a press at the left does. */
export interface Goes {
  show: (owner: string) => void
  toTab: (owner: string, tab: string) => void
  newTab: (owner: string, address?: string) => void
  /** In the person's own browser: in the tab in front, or in a new one. */
  open: (address: string, inNew: boolean) => void
  session: (id: string) => void
}

const facts = (g: Tabs) => g.tabs.find((t) => t.id === g.front) ?? g.tabs[0]
const closeTab = (owner: string, t: TabFacts) => { wasClosed(owner, t); return coreSend('DELETE', `/browser/places/${encodeURIComponent(owner)}/tabs/${encodeURIComponent(t.id)}`) }
const say = (e: Error) => toast(`Not closed. ${e.message}`, undefined, 'task-failed')
const closeOne = (owner: string, t: TabFacts) => void closeTab(owner, t).then(readGroups, say)
const closeAll = (g: Tabs) => void Promise.all(g.tabs.map((t) => closeTab(g.owner, t))).then(readGroups, say)

/** What the person calls a browser: a session by its title. */
export function useTitles() {
  const sessions = useReal((s) => s.list)
  return (owner: string) => (isPerson(owner) ? 'Your tabs' : sessions?.find((s) => s.id === owner)?.title ?? 'A session')
}

export function Places({ owner, view, q, onEmpty, goes }: { owner: string; view: View; q: string; onEmpty: () => void; goes: Goes }) {
  const { groups, profiles } = useBrowser()
  const { visits, bookmarks } = useKept()
  const titleOf = useTitles()
  const [naming, setNaming] = useState<Bookmark | null>(null)
  const needle = q.trim()
  const of = (o: string) => groups?.find((g) => g.owner === o)
  const theirs = (groups ?? []).filter((g) => !isPerson(g.owner) && g.tabs.length)
  const isShown = (o: string) => view === 'pages' && o === owner

  const closing = (g: Tabs | undefined): MenuEntry[] => (g?.tabs.length ? [{ kind: 'sep' }, { label: g.tabs.length === 1 ? 'Close its tab' : `Close its ${plural(g.tabs.length, 'tab')}`, lead: <Icon icon={X} size="sm" />, onSelect: () => closeAll(g) }] : [])
  const marked = (b: Bookmark) => (
    <Row key={b.address} lead={<Icon icon={Star} size="sm" />} title={named(b)} name={named(b)} onSelect={() => goes.open(b.address, false)} menu={[
      { label: 'Open in a new tab', lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => goes.open(b.address, true) },
      { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(b.address) },
      { label: 'Rename…', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setNaming(b) },
      { kind: 'sep' },
      { label: 'Take the bookmark off', lead: <Icon icon={StarOff} size="sm" />, onSelect: () => mark(b) },
    ]} />
  )

  const renaming = naming && <Rename of={naming} onClose={() => setNaming(null)} />

  if (needle) return <>{searched()}{renaming}</>
  if (!groups || !profiles) return <Skeleton rows={5} lead />
  return (
    <>
      <List label="Browsers">
        <Group label="Your tabs">
          {(profiles.length ? profiles : ['mine', 'private'].map((id) => ({ id, name: nameOf(null, id), private: id === 'private' }))).map((p) => {
            const o = `${PERSON}${p.id}`, g = of(o)
            return <Place key={p.id} icon={p.private ? EyeOff : p.id === 'mine' ? UserRound : KeyRound} name={p.name} count={g?.tabs.length} current={isShown(o)} onSelect={() => goes.show(o)}
              menu={[{ label: 'New tab in it', lead: <Icon icon={Plus} size="sm" />, onSelect: () => goes.newTab(o) }, ...closing(g)]} />
          })}
        </Group>
        <Group label="Sessions’ tabs">
          {!theirs.length && <p className="br-places__none">No session has a page open. When Demido opens one, it is here.</p>}
          {theirs.map((g) => {
            const title = titleOf(g.owner), at = facts(g)
            return <Row key={g.owner} lead={<Dot owner={g.owner} />} title={title} sub={at && nameOfTab(at)} end={g.tabs.length > 1 ? plural(g.tabs.length, 'tab') : undefined} current={isShown(g.owner)} onSelect={() => goes.show(g.owner)} menu={[
              { label: 'Its session', lead: <Icon icon={MessageSquare} size="sm" />, onSelect: () => goes.session(g.owner) },
              { label: 'New tab in it', lead: <Icon icon={Plus} size="sm" />, onSelect: () => goes.newTab(g.owner) },
              { kind: 'more', label: 'Its tabs', lead: <Icon icon={Globe} size="sm" />, items: g.tabs.map((t) => ({ label: nameOfTab(t), checked: t.id === g.front, onSelect: () => goes.toTab(g.owner, t.id) })) },
              { kind: 'sep' },
              { kind: 'label', label: g.profile === 'private' ? 'Private: nothing of yours in it' : `Signed in as in ${nameOf(profiles, g.profile)}` },
              ...closing(g),
            ]} />
          })}
        </Group>
        {bookmarks.length > 0 && <Group label="Bookmarks" fold="browser.bookmarks"><Some of={bookmarks}>{marked}</Some></Group>}
      </List>
      {renaming}
    </>
  )

  /** Tabs by their page and address, or by their session, which then keeps all of them; bookmarks; pages they were on. */
  function searched() {
    const tabs = (groups ?? []).flatMap((g) => {
      const all = !isPerson(g.owner) && answers(needle, titleOf(g.owner), '')
      return g.tabs.filter((t) => all || answers(needle, blank(t.address) ? 'New tab' : `${t.title} ${t.address}`, titleOf(g.owner))).map((t) => ({ g, t }))
    })
    const marks = found(bookmarks, needle)
    const were = found(visits, needle).filter((v) => !marks.some((b) => b.address === v.address))
    if (!tabs.length && !marks.length && !were.length) return <Empty compact icon={SearchX} title={`Nothing answers to “${needle}”`} text="Tabs, bookmarks and the pages you were on are searched." action={<>
      <Button size="sm" onClick={() => goes.open(needle, true)}>Search the web</Button><Button size="sm" variant="ghost" onClick={onEmpty}>Show everything</Button></>} />
    return (
      <List label="Found">
        {tabs.length > 0 && <Group label="Tabs"><Some of={tabs}>{({ g, t }) => (
          <Row key={`${g.owner} ${t.id}`} lead={isPerson(g.owner) ? <Icon icon={Globe} size="sm" /> : <Dot owner={g.owner} />} title={nameOfTab(t)} sub={[isPerson(g.owner) ? nameOf(profiles, g.profile) : titleOf(g.owner), !blank(t.address) && host(t.address)].filter(Boolean).join(' · ')}
            current={isShown(g.owner) && t.id === g.front} onSelect={() => goes.toTab(g.owner, t.id)} menu={[
              ...(blank(t.address) ? [] : [{ label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(t.address) }]),
              { label: 'Close', lead: <Icon icon={X} size="sm" />, onSelect: () => closeOne(g.owner, t) },
            ]} />
        )}</Some></Group>}
        {marks.length > 0 && <Group label="Bookmarks">{marks.map(marked)}</Group>}
        {were.length > 0 && <Group label="Pages you were on"><Some of={were} first={40}>{(v) => <Row key={v.address} lead={<Icon icon={History} size="sm" />} title={named(v)} sub={readable(v.address)} onSelect={() => goes.open(v.address, false)} menu={visitMenu(v, goes.open)} />}</Some></Group>}
      </List>
    )
  }
}

/** The colour a session's browser has everywhere. */
const Dot = ({ owner }: { owner: string }) => <span className="br-places__dot" style={{ '--_of': colourOf(owner) } as React.CSSProperties} />

/** Under the list: what is not a page, and is a press away. */
export function PlacesFoot({ view, onView }: { view: View; onView: (v: View) => void }) {
  return <>
    <Place icon={History} name="History" current={view === 'history'} onSelect={() => onView('history')} />
    <Place icon={Download} name="Downloads" current={view === 'downloads'} onSelect={() => onView('downloads')} />
  </>
}

function Rename({ of, onClose }: { of: Bookmark; onClose: () => void }) {
  const [name, setName] = useState(named(of))
  const keep = () => { if (name.trim()) { renameBookmark(of.address, name.trim()); onClose() } }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Rename the bookmark" text={readable(of.address)} actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name.trim()} onClick={keep}>Rename</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); keep() }}><input className="d-input br-wide" autoFocus aria-label="Its name" value={name} onChange={(e) => setName(e.target.value)} onFocus={(e) => e.currentTarget.select()} /></form>
    </Dialog>
  )
}
