/* The Browser (DECISIONS Z20, Z21): one browser for the person and for every session. At the left the browsers there are,
   in the middle the one that is shown, live and used as any browser is, its tabs on top; at the right what Demido did in
   it, or a question about its page. */
import { useEffect, useRef, useState, type RefObject } from 'react'
import { useLocation, useNavigate } from 'react-router'
import { AppWindow, Ellipsis, KeyRound, Plus, Settings2 } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { front, isPerson, PERSON, readGroups, readProfiles, useBrowser, watchBrowser } from '@/data/browser'
import { useReal } from '@/data/real-sessions'
import { setSetting, setting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { AskBeside } from '@/features/sessions/ask-beside'
import { Inside } from '@/features/tools/part'
import { Button, Icon, Menu, Skeleton, Tip } from '@/ui'
import { useKeysHere } from '@/ui/keys'
import { Find } from '@/ui/list'
import { Main, Screen, Side, useScreen } from '@/ui/screen'
import { useSearched } from '@/ui/searched'
import { Did } from './did'
import { DownloadsPage } from './downloads'
import { ForgetHistory, HistoryPage } from './history'
import { actOf } from './keys'
import { useLive, type Live } from './live'
import { Places, PlacesFoot, useTitles, type Goes, type View } from './places'
import { Program } from './program'
import { SignIns } from './signins'
import { Stage } from './stage'
import { Start } from './start'
import { Strip, Toolbar, useControls, type Around } from './toolbar'
import { nameOfTab } from './words'
import './browser.css'

const LAST = 'demido.browser.owner'

export function Browser() {
  const { search, key } = useLocation()
  const navigate = useNavigate()
  const [owner, setOwner] = useState(() => localStorage.getItem(LAST) ?? `${PERSON}mine`)
  /** The person's own browser that was shown last: a bookmark opens there while a session's is shown. */
  const [yours, setYours] = useState(() => (isPerson(owner) ? owner : `${PERSON}mine`))
  const [view, setView] = useState<View>('pages')
  const [managing, setManaging] = useState(false)
  const [asking, setAsking] = useState(false)
  const [q, setQ] = useSearched()
  const [here, setHere] = useState<boolean | null>(null)
  const live = useRef<Live | null>(null)
  const root = useRef<HTMLSpanElement>(null)
  const titleOf = useTitles()

  useEffect(() => {
    watchBrowser()
    void readProfiles()
    void readGroups()
    const read = () => void coreGet<{ kept: unknown }>('/browser').then((s) => setHere(Boolean(s.kept)), () => setHere(false))
    read()
    const offs = ['browser.downloaded', 'browser.removed'].map((kind) => onCoreEvent(kind, read))
    return () => offs.forEach((off) => off())
  }, [])
  const show = (o: string) => {
    setOwner(o)
    if (isPerson(o)) setYours(o)
    setView('pages')
    try { localStorage.setItem(LAST, o) } catch { /* the same one is not shown first next time */ }
  }
  // A place named in the address: a session's tabs, or the person's own.
  useEffect(() => { const place = new URLSearchParams(search).get('place'); if (place) show(place) }, [search, key])
  // A set of sign-ins or a session that was deleted has no tabs to show.
  const { profiles, groups } = useBrowser()
  const sessions = useReal((s) => s.list)
  const gone = isPerson(owner) ? Boolean(profiles?.length && !profiles.some((p) => `${PERSON}${p.id}` === owner)) : Boolean(sessions && groups && ![...sessions.map((s) => s.id), ...groups.map((g) => g.owner)].includes(owner))
  useEffect(() => { if (gone) show(`${PERSON}mine`) }, [gone])

  /** The live view of a place, where it is the one that is shown. */
  const shown = (o: string) => (view === 'pages' && o === owner && live.current?.state === 'open' ? live.current : null)
  const goes: Goes = {
    show,
    session: (id) => navigate(`/sessions/${encodeURIComponent(id)}`),
    toTab: (o, tab) => {
      const now = shown(o)
      if (now) return now.activate(tab)
      void front(o, tab).then(() => show(o), (e: Error) => toast(`Not shown. ${e.message}`, undefined, 'task-failed'))
    },
    newTab: async (o, address) => {
      const now = shown(o)
      if (now) return now.newTab(address)
      // One with no tab yet comes up with an empty one.
      if (!address && !groups?.find((g) => g.owner === o)?.tabs.length) return show(o)
      try { await coreSend('POST', `/browser/places/${encodeURIComponent(o)}/tabs`, address ? { address } : {}); show(o); void readGroups() } catch (e) { toast(`No tab. ${(e as Error).message}`, undefined, 'task-failed') }
    },
    open: (address, inNew) => { const now = inNew ? null : shown(yours); if (now) now.go(address); else goes.newTab(yours, address) },
  }
  const signs = () => setManaging(true)
  useKeysHere(root, here === true && view !== 'pages', (e) => { if (actOf(e) === 'new') { e.preventDefault(); goes.newTab(yours) } })

  const page = here === false && view === 'pages' ? 'program' : view
  const session = isPerson(owner) ? null : owner
  const asks = asking && page === 'pages'
  return (
    <Screen name="browser" className="br" place={`${page} ${owner}`} detailsTitle={asks ? 'Ask about this page' : 'What was done here'}
      details={asks ? <AskBeside about={{ kind: 'page', owner }} title="Ask about this page"
        suggestions={['What is this page about, in two lines?', 'What does it say I should do next?', 'Is there anything here I should be careful of?']} />
        : page === 'pages' && session ? <Did session={session} /> : undefined}>
      <Side icon={AppWindow} title="Browser" label="Browsers and bookmarks" foot={<PlacesFoot view={page} onView={setView} />}
        find={<Find main={false} value={q} onChange={setQ} label="Search tabs, bookmarks and history" placeholder="Search" />}
        actions={<>
          <Tip label="A new tab of your own" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="New tab of your own" disabled={!here} onClick={() => goes.newTab(yours)}><Icon icon={Plus} /></Button></Tip>
          <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for the browser"><Icon icon={Ellipsis} /></Button>} items={[
            { label: 'Sets of sign-ins…', lead: <Icon icon={KeyRound} size="sm" />, onSelect: signs },
            { label: 'The program', lead: <Icon icon={Settings2} size="sm" />, onSelect: () => setView('program') },
          ]} />
        </>}>
        <Places owner={owner} view={page} q={q} onEmpty={() => setQ('')} goes={goes} />
      </Side>
      {here === null && page === 'pages' ? <Main><Inside><Skeleton rows={6} /></Inside></Main>
        : page === 'program' ? <Program onBack={here ? () => setView('pages') : undefined} onSession={goes.session} />
        : page === 'history' ? <Main title="History" actions={<ForgetHistory />}><HistoryPage onOpen={(address) => goes.newTab(yours, address)} /></Main>
        : page === 'downloads' ? <Main title="Downloads"><DownloadsPage /></Main>
        : <Pages key={owner} owner={owner} handle={live} around={{ asking, onAsk: () => setAsking(!asking), onHistory: () => setView('history'), onSigns: signs, onPlace: show, onSession: session ? () => goes.session(session) : undefined }} />}
      <Panel asking={asks} onAsk={setAsking} />
      <span ref={root} hidden />
      {managing && <SignIns onClose={() => setManaging(false)} />}
    </Screen>
  )
}

/** The browser that is shown: its tabs, its tools, its page. */
function Pages({ owner, handle, around }: { owner: string; handle: RefObject<Live | null>; around: Around }) {
  const live = useLive(owner)
  const controls = useControls(live, around)
  const root = useRef<HTMLHeadingElement>(null)
  useEffect(() => { handle.current = live; return () => { handle.current = null } })
  useKeysHere(root, true, (e) => { if (controls.press(e)) e.preventDefault() })
  return (
    <Main flush lead={<Strip live={live} />} below={<Toolbar live={live} controls={controls} />}>
      <h1 ref={root} className="d-visually-hidden">{live.tab ? nameOfTab(live.tab) : 'Browser'}</h1>
      <Stage live={live} press={controls.press} profile={controls.signs.profile} start={<Start live={live} front onHistory={around.onHistory} />} />
    </Main>
  )
}

const PANEL = 'ui.inspector.browser'
/** The panel at the right comes with a question, and a question goes with its panel, which is then as it was before. */
function Panel({ asking, onAsk }: { asking: boolean; onAsk: (on: boolean) => void }) {
  const { details } = useScreen()
  const open = Boolean(details?.open)
  const was = useRef<{ kept: boolean; opened: boolean; seen: boolean } | null>(null)
  useEffect(() => {
    const before = was.current
    if (!asking) {
      was.current = null
      if (before && setting(PANEL, true) !== before.kept) setSetting(PANEL, before.kept)
      else if (before?.opened && open) details!.toggle()
    } else if (!before) {
      was.current = { kept: setting(PANEL, true), opened: !open, seen: open }
      if (!open) details?.toggle()
    } else if (open) before.seen = true
    else if (before.seen) onAsk(false)
  }, [asking, open])
  return null
}

export const feature: Feature = {
  id: 'browser', title: 'Browser', icon: AppWindow, group: 'connect', order: 0, path: 'browser', Page: Browser,
  // In the dock since wave D (DECISIONS Z21): one browser for every session's tabs, and the person's own.
  settings: [{ id: 'browser', title: 'Browser', order: 6.5, settings: [] }],
}
