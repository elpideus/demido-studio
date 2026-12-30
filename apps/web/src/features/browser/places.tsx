/* What stands at the left: the browsers there are (the person's own, one for each set of sign-ins, and each session's), and
   their bookmarks. The tabs of the one that is shown are over its page; a search here finds those of all of them. */
import { Copy, Download, EyeOff, Globe, History, KeyRound, MessageSquare, Plus, SearchX, Star, UserRound, X } from 'lucide-react'
import { coreSend } from '@/data/core'
import { colourOf, isPerson, nameOf, PERSON, readGroups, useBrowser, type Group as Tabs, type TabFacts } from '@/data/browser'
import { answers } from '@/data/find'
import { useReal } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { Button, Empty, Icon, Skeleton, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { plural } from '@/ui/format'
import { Group, List, Place, Row, Some } from '@/ui/list'
import { Bookmarks, useMarkMenu } from './bookmarks'
import { mayBeLeft } from './downloads'
import { visitMenu } from './history'
import { SiteIcon } from './icon'
import { found, named, pagesOf, useKept, wasClosed } from './kept'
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
/** Closes a tab. One whose page asks first whether it may be left stays: it is in front now, with its question over it. */
const closeTab = async (owner: string, t: TabFacts, last: boolean) => {
  if (last && !(await mayBeLeft(owner))) return
  if (await coreSend<boolean>('DELETE', `/browser/places/${encodeURIComponent(owner)}/tabs/${encodeURIComponent(t.id)}`)) wasClosed(owner, t)
  else toast(`${nameOfTab(t)} asks first whether it may be closed.`)
}
const say = (e: Error) => toast(`Not closed. ${e.message}`, undefined, 'task-failed')
const closeOne = (g: Tabs, t: TabFacts) => void closeTab(g.owner, t, g.tabs.length === 1).then(readGroups, say)
const closeAll = async (g: Tabs) => { if (await mayBeLeft(g.owner)) await Promise.all(g.tabs.map((t) => closeTab(g.owner, t, false))).then(readGroups, say) }

/** What the person calls a browser: a session by its title. */
export function useTitles() {
  const sessions = useReal((s) => s.list)
  return (owner: string) => (isPerson(owner) ? 'Your tabs' : sessions?.find((s) => s.id === owner)?.title ?? 'A session')
}

export function Places({ owner, view, q, onEmpty, goes }: { owner: string; view: View; q: string; onEmpty: () => void; goes: Goes }) {
  const { groups, profiles } = useBrowser()
  const { visits, bookmarks } = useKept()
  const titleOf = useTitles()
  const marks = useMarkMenu(goes)
  const needle = q.trim()
  const of = (o: string) => groups?.find((g) => g.owner === o)
  const theirs = (groups ?? []).filter((g) => !isPerson(g.owner) && g.tabs.length)
  const isShown = (o: string) => view === 'pages' && o === owner

  const closing = (g: Tabs | undefined): MenuEntry[] => (g?.tabs.length ? [{ kind: 'sep' }, { label: g.tabs.length === 1 ? 'Close its tab' : `Close its ${plural(g.tabs.length, 'tab')}`, lead: <Icon icon={X} size="sm" />, onSelect: () => void closeAll(g) }] : [])
  if (needle) return <>{searched()}{marks.dialog}</>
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
        <Bookmarks goes={goes} />
      </List>
    </>
  )

  /** Tabs by their page and address, or by their session, which then keeps all of them; bookmarks; pages they were on. */
  function searched() {
    const tabs = (groups ?? []).flatMap((g) => {
      const all = !isPerson(g.owner) && answers(needle, titleOf(g.owner), '')
      return g.tabs.filter((t) => all || answers(needle, blank(t.address) ? 'New tab' : `${t.title} ${t.address}`, titleOf(g.owner))).map((t) => ({ g, t }))
    })
    const marked = found(pagesOf(bookmarks), needle)
    const were = found(visits, needle).filter((v) => !marked.some((b) => b.address === v.address))
    if (!tabs.length && !marked.length && !were.length) return <Empty compact icon={SearchX} title={`Nothing answers to “${needle}”`} text="Tabs, bookmarks and the pages you were on are searched." action={<>
      <Button size="sm" onClick={() => goes.open(needle, true)}>Search the web</Button><Button size="sm" variant="ghost" onClick={onEmpty}>Show everything</Button></>} />
    return (
      <List label="Found">
        {tabs.length > 0 && <Group label="Tabs"><Some of={tabs}>{({ g, t }) => (
          <Row key={`${g.owner} ${t.id}`} lead={isPerson(g.owner) ? <SiteIcon icon={t.icon} /> : <Dot owner={g.owner} />} title={nameOfTab(t)} sub={[isPerson(g.owner) ? nameOf(profiles, g.profile) : titleOf(g.owner), !blank(t.address) && host(t.address)].filter(Boolean).join(' · ')}
            current={isShown(g.owner) && t.id === g.front} onSelect={() => goes.toTab(g.owner, t.id)} menu={[
              ...(blank(t.address) ? [] : [{ label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(t.address) }]),
              { label: 'Close', lead: <Icon icon={X} size="sm" />, onSelect: () => closeOne(g, t) },
            ]} />
        )}</Some></Group>}
        {marked.length > 0 && <Group label="Bookmarks"><Some of={marked}>{(b) => <Row key={b.id} lead={<SiteIcon icon={b.icon} or={Star} />} title={named(b)} sub={readable(b.address)} onSelect={() => goes.open(b.address, false)} menu={marks.of(b)} />}</Some></Group>}
        {were.length > 0 && <Group label="Pages you were on"><Some of={were} first={40}>{(v) => <Row key={v.address} lead={<SiteIcon icon={v.icon} or={History} />} title={named(v)} sub={readable(v.address)} onSelect={() => goes.open(v.address, false)} menu={visitMenu(v, goes.open)} />}</Some></Group>}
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
