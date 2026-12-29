/* The Browser (DECISIONS Z20, Z21; research note 47): one browser for every session. Down the side every group of
   tabs open: the person's own first, in the set of sign-ins they chose, then each session's, in a colour of its own
   (Chrome's nine), with the set it uses; the place chosen is drawn beside, live, used as any browser is. The person's
   sets of sign-ins are made, renamed and deleted here, and the program itself is one press away. */
import { useEffect, useMemo, useState } from 'react'
import { useLocation, useNavigate } from 'react-router'
import { AppWindow, ChevronDown, ChevronRight, Copy, Globe, KeyRound, MessageSquare, Plus, SearchX, Settings2, Trash2, X } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { coreGet, coreSend } from '@/data/core'
import { addProfile, colourOf, front, isPerson, nameOf, PERSON, readGroups, readProfiles, removeProfile, renameProfile, useBrowser, watchBrowser, type Group, type Profile } from '@/data/browser'
import { answers } from '@/data/find'
import { useReal } from '@/data/real-sessions'
import { setSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, ContextMenu, Dialog, Empty, Glyph, Icon, Select, Signal, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { Find } from '@/ui/list'
import { useSearched } from '@/ui/searched'
import { LiveBrowser } from '@/features/sessions/live-browser'
import { AskBeside } from '@/features/sessions/ask-beside'
import { Program } from './program'

const LAST = 'demido.browser.owner'
const host = (address: string) => { try { return new URL(address).host } catch { return address } }
const blank = (address: string) => !address || address === 'about:blank'
const mb = (n: number) => (n < 1_000_000 ? `${Math.max(1, Math.round(n / 1000))} kB` : `${(n / 1_000_000).toFixed(1)} MB`)

/** The person's sets of sign-ins: made, renamed, deleted (for good, with every site signed out), and the one new
    sessions use. */
function SignIns({ onClose }: { onClose: () => void }) {
  const profiles = useBrowser((s) => s.profiles)
  const byDefault = useBrowser((s) => s.byDefault)
  const [naming, setNaming] = useState('')
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null)
  const [deleting, setDeleting] = useState<Profile | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const kept = (profiles ?? []).filter((p) => !p.private)
  const add = async () => {
    try { await addProfile(naming.trim()); setNaming(''); setProblem(null); void readProfiles() } catch (e) { setProblem((e as Error).message) }
  }
  return (
    <Dialog wide open onOpenChange={(o) => !o && onClose()} title="Sets of sign-ins"
      text="Each is a profile of Demido's browser of its own: what you sign in to there is kept between restarts, for every session that uses it. Private has nothing of yours, and forgets its cookies when its tabs close."
      actions={<Button variant="primary" onClick={onClose}>Done</Button>}>
      <ul className="d-list bw__profiles">
        {kept.map((p) => (
          <li key={p.id} className="d-row bw__profile">
            <span className="d-row__lead"><Icon icon={KeyRound} size="sm" /></span>
            {renaming?.id === p.id
              ? <form className="bw__rename" onSubmit={(e) => { e.preventDefault(); void renameProfile(p.id, renaming.name).then(() => { setRenaming(null); void readProfiles() }, (err: Error) => setProblem(err.message)) }}>
                  <input className="d-input" autoFocus value={renaming.name} aria-label="Its name" onChange={(e) => setRenaming({ id: p.id, name: e.target.value })} onKeyDown={(e) => { if (e.key === 'Escape') setRenaming(null) }} />
                </form>
              : <span className="d-row__text"><span className="d-row__title">{p.name}</span><span className="d-row__sub">{p.size ? `${mb(p.size)} kept` : 'Nothing kept yet'}{p.id === byDefault ? ' · new sessions use it' : ''}</span></span>}
            <Button size="sm" variant="ghost" onClick={() => setRenaming({ id: p.id, name: p.name })}>Rename</Button>
            <Button size="sm" variant="ghost" onClick={() => setDeleting(p)}><Icon icon={Trash2} size="sm" />Delete</Button>
          </li>
        ))}
      </ul>
      <form className="bw__new-profile" onSubmit={(e) => { e.preventDefault(); if (naming.trim()) void add() }}>
        <input className="d-input" placeholder="A new set: Work, Family…" aria-label="A new set of sign-ins" value={naming} onChange={(e) => { setNaming(e.target.value); setProblem(null) }} />
        <Button type="submit" disabled={!naming.trim()}><Icon icon={Plus} size="sm" />Make it</Button>
      </form>
      <div className="bw__default">
        <span>New sessions use</span>
        <Select label="New sessions use" value={byDefault} onChange={(v) => setSetting('browser.profile', v)} options={(profiles ?? []).map((p) => ({ value: p.id, label: p.private ? 'Private: nothing of yours' : p.name }))} />
      </div>
      {problem && <Signal level="caution">{problem}</Signal>}
      {deleting && (
        <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={`Delete the sign-ins in ${deleting.name}?`}
          text={`Every site signed in to there is signed out, for good: its cookies, its storage and its history are deleted from this computer (${deleting.size ? mb(deleting.size) : 'nothing kept yet'}). The sessions that used it use ${nameOf(profiles, byDefault === deleting.id ? 'mine' : byDefault)} from then on.`}
          actions={<><Button onClick={() => setDeleting(null)}>Cancel</Button><Button variant="danger" onClick={() => void removeProfile(deleting.id).then(() => { toast(`${deleting.name} deleted, with its sign-ins.`, undefined, 'task-done'); setDeleting(null); void readProfiles() }, (e: Error) => setProblem(e.message))}>Delete for good</Button></>} />
      )}
    </Dialog>
  )
}

function GroupList({ group, title, shown, onShow, onChoose }: { group: Group; title: string; shown: boolean; onShow: () => void; onChoose: (tab: string) => void }) {
  const profiles = useBrowser((s) => s.profiles)
  const navigate = useNavigate()
  const [folded, setFolded] = useState(false)
  const close = (tab: string) => void coreSend('DELETE', `/browser/places/${encodeURIComponent(group.owner)}/tabs/${encodeURIComponent(tab)}`).then(() => readGroups())
  return (
    <li className="bw__group" style={{ '--group': colourOf(group.owner) } as React.CSSProperties}>
      <div className="bw__group-head" data-shown={shown ? '' : undefined}>
        <button type="button" className="bw__fold" aria-expanded={!folded} aria-label={folded ? `Unfold ${title}` : `Fold ${title}`} onClick={() => setFolded(!folded)}><Icon icon={folded ? ChevronRight : ChevronDown} size="sm" /></button>
        <button type="button" className="bw__group-name" onClick={onShow}>
          <span className="bw__dot" aria-hidden="true" />
          <span className="bw__group-title">{title}</span>
          <span className="bw__group-profile">{nameOf(profiles, group.profile)} · {group.tabs.length === 1 ? '1 tab' : `${group.tabs.length} tabs`}</span>
        </button>
        {!isPerson(group.owner) && <Tip label="Its session"><Button size="sm" variant="ghost" iconOnly aria-label="Its session" onClick={() => navigate(`/sessions/${encodeURIComponent(group.owner)}`)}><Icon icon={MessageSquare} size="sm" /></Button></Tip>}
      </div>
      {!folded && (
        <ul className="d-list bw__tabs">
          {group.tabs.map((t) => {
            const menu: MenuEntry[] = [
              ...(!blank(t.address) ? [{ label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(t.address) }] : []),
              { label: 'Close', lead: <Icon icon={X} size="sm" />, onSelect: () => close(t.id) },
            ]
            return (
              <li key={t.id}>
                <ContextMenu items={menu}>
                  <span className="bw__tab" aria-current={shown && t.id === group.front ? 'true' : undefined}>
                    <button type="button" className="bw__tab-name" title={t.address} onClick={() => onChoose(t.id)}>
                      <Icon icon={Globe} size="sm" /><span>{blank(t.address) ? 'New tab' : t.title || host(t.address)}</span>
                    </button>
                    <button type="button" className="bw__tab-close" aria-label={`Close ${t.title || 'the tab'}`} onClick={() => close(t.id)}><Icon icon={X} size="sm" /></button>
                  </span>
                </ContextMenu>
              </li>
            )
          })}
        </ul>
      )}
    </li>
  )
}

export function Browser() {
  const location = useLocation()
  const groups = useBrowser((s) => s.groups)
  const profiles = useBrowser((s) => s.profiles)
  const sessions = useReal((s) => s.list)
  const [owner, setOwner] = useState<string>(() => localStorage.getItem(LAST) ?? `${PERSON}mine`)
  const [yours, setYours] = useState<string>(() => (localStorage.getItem(LAST) ?? '').startsWith(PERSON) ? localStorage.getItem(LAST)!.slice(PERSON.length) : 'mine')
  const [view, setView] = useState<'tabs' | 'program'>('tabs')
  const [managing, setManaging] = useState(false)
  // The one ask panel (I26), beside the page in front.
  const [askOpen, setAskOpen] = useState(false)
  const [q, setQ] = useSearched()
  const [downloaded, setDownloaded] = useState<boolean | null>(null)
  useEffect(() => { watchBrowser(); void readProfiles(); void readGroups() }, [])
  useEffect(() => { coreGet<{ kept: unknown }>('/browser').then((s) => setDownloaded(Boolean(s.kept)), () => setDownloaded(false)) }, [view])
  useEffect(() => { localStorage.setItem(LAST, owner) }, [owner])
  // A place named in the address: a session's tabs (its page shown for the person), or the person's own.
  useEffect(() => {
    const place = new URLSearchParams(location.search).get('place')
    if (place) { setOwner(place); setView('tabs') }
  }, [location.search])
  const titleOf = (o: string) => (isPerson(o) ? 'Your tabs' : sessions?.find((s) => s.id === o)?.title ?? 'A session')
  const shownGroups = useMemo(() => {
    const all = [...(groups ?? [])]
    // The person's own, in the set they chose, is always there to open a tab in.
    if (!all.some((g) => g.owner === `${PERSON}${yours}`)) all.unshift({ owner: `${PERSON}${yours}`, profile: yours, tabs: [], front: null })
    return all
  }, [groups, yours])
  const newTab = async (o: string) => {
    setOwner(o)
    try { await coreSend('POST', `/browser/places/${encodeURIComponent(o)}/tabs`, {}); void readGroups() } catch (e) { toast(`No tab. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  if (view === 'program' || downloaded === false) return <Program onBack={downloaded ? () => setView('tabs') : undefined} />
  // By a page's name and address, and by the session it is in, which then keeps all of its tabs.
  const needle = q.trim()
  const found = !needle ? shownGroups : shownGroups.flatMap((g) => {
    if (!isPerson(g.owner) && answers(needle, titleOf(g.owner), '')) return g
    const tabs = g.tabs.filter((t) => answers(needle, blank(t.address) ? 'New tab' : `${t.title} ${t.address}`, titleOf(g.owner)))
    return tabs.length ? { ...g, tabs } : []
  })
  const own = found.filter((g) => isPerson(g.owner))
  const theirs = found.filter((g) => !isPerson(g.owner))
  return (
    <div className="app-split bw" data-ask={askOpen ? '' : undefined}>
      <aside className="app-side" aria-label="Tabs">
        <div className="app-side__head">
          <span className="d-type-headline">Browser</span>
          <span className="app-spacer" />
          <Tip label="A new tab of your own"><Button size="sm" variant="ghost" iconOnly aria-label="New tab" onClick={() => void newTab(`${PERSON}${yours}`)}><Icon icon={Plus} size="sm" /></Button></Tip>
          <Tip label="Sets of sign-ins"><Button size="sm" variant="ghost" iconOnly aria-label="Sets of sign-ins" onClick={() => setManaging(true)}><Icon icon={KeyRound} size="sm" /></Button></Tip>
          <Tip label="The program"><Button size="sm" variant="ghost" iconOnly aria-label="The program" onClick={() => setView('program')}><Icon icon={Settings2} size="sm" /></Button></Tip>
        </div>
        {profiles && profiles.length > 2 && (
          <Select label="Your new tabs in" value={yours} onChange={(v) => { setYours(v); setOwner(`${PERSON}${v}`) }} options={profiles.map((p) => ({ value: p.id, label: p.private ? 'Private: nothing kept' : `Your tabs in ${p.name}` }))} />
        )}
        {groups && groups.some((g) => g.tabs.length) && <Find value={q} onChange={setQ} label="Search tabs" />}
        <div className="app-side__scroll">
          {!groups ? <p className="app-empty"><Glyph name="task-running" busy /> Reading the tabs…</p> : (
            <>
              <ul className="bw__groups">{own.map((g) => <GroupList key={g.owner} group={g} title={titleOf(g.owner)} shown={g.owner === owner} onShow={() => setOwner(g.owner)} onChoose={(tab) => { setOwner(g.owner); void front(g.owner, tab) }} />)}</ul>
              {needle && !found.length && <Empty compact icon={SearchX} title={`No tab answers to “${needle}”`} action={<Button size="sm" onClick={() => setQ('')}>Show all tabs</Button>} />}
              {(!needle || theirs.length > 0) && <p className="d-list__label">Sessions' tabs</p>}
              {needle && !theirs.length ? null : !theirs.length ? <p className="app-empty">No session has a page open. A model opens one, and its tabs are listed here in a colour of their own.</p>
                : <ul className="bw__groups">{theirs.map((g) => <GroupList key={g.owner} group={g} title={titleOf(g.owner)} shown={g.owner === owner} onShow={() => setOwner(g.owner)} onChoose={(tab) => { setOwner(g.owner); void front(g.owner, tab) }} />)}</ul>}
            </>
          )}
        </div>
      </aside>
      {downloaded === null ? <Empty icon={AppWindow} title="Reading the browser…" text="" />
        : <LiveBrowser key={owner} session={owner} bare wide onWide={() => {}} onClose={() => {}} onAsk={() => setAskOpen(!askOpen)} asking={askOpen} />}
      {askOpen && <AskBeside about={{ kind: 'page', owner }} title={isPerson(owner) ? 'About the page in your tabs' : `About the page in ${titleOf(owner)}`} onClose={() => setAskOpen(false)}
        suggestions={['What is this page about, in two lines?', 'What does it say I should do next?', 'Is there anything here I should be careful of?']} />}
      {managing && <SignIns onClose={() => setManaging(false)} />}
    </div>
  )
}

export const feature: Feature = {
  id: 'browser', title: 'Browser', icon: AppWindow, group: 'connect', order: 0, path: 'browser', Page: Browser,
  // In the dock since wave D (DECISIONS Z21): one browser for every session's tabs, and the person's own.
  settings: [{ id: 'browser', title: 'Browser', order: 6.5, settings: [] }],
}
