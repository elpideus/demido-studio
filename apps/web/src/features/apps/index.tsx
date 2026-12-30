/* Apps (DECISIONS I14 to I16; research note 48, wave F): programs and pages a model made when the person asked, or the person
   added from a file. The launcher opens them; this is where they are looked after: what each is, what it may use of the
   person's (any of it can be taken back), whether it is on the dock, its versions (any can be gone back to), changing it by
   asking a model, saving it as a file to share, and deleting it. Each runs in a frame of no origin of its own
   (`frame.tsx`). One added from a file is looked at first by Demido's code and, when asked, by one of the person's models. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Route, Routes, useNavigate, useParams } from 'react-router'
import type { LucideIcon } from 'lucide-react'
import { AppWindow, Bell, Bot, Copy, Database, Download, Eraser, FileUp, Globe, KeyRound, LayoutGrid, MessageSquare, PenLine, Pin, PinOff, Play, Plus, SearchX, ShieldCheck, Trash2, WandSparkles } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { addApp, appFile, changeApp, checkApp, iconOf, modelForApps, readAppFile, readApps, removeApp, reviewApp, said, toVersion, useApps, versionsOf, watchApps, type AppSummary, type Checked, type Version } from '@/data/apps'
import { coreGet, coreSend } from '@/data/core'
import { answers } from '@/data/find'
import { refresh, useRead } from '@/data/read'
import { useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { AuditShown, type Audit } from '@/desktop/audit'
import { open as openWindow } from '@/desktop/store'
import { FromTop, Inside, OnlyNarrow, Part, StayInList } from '@/features/tools/part'
import { Button, ContextMenu, Dialog, Empty, Glyph, Icon, SettingRow, Signal, Skeleton, Switch, Tip, Toggle, type MenuEntry } from '@/ui'
import { longTime, plural, shortSize, shortTime } from '@/ui/format'
import { Fact, FactList, Find, Fold, List, Place, Row, Some } from '@/ui/list'
import { Main, Screen, Side } from '@/ui/screen'
import { useSearched } from '@/ui/searched'
import { Asking } from './ask'
import { AppFrame } from './frame'
import './apps.css'

/** What is done with an app from more than one place: each says when it did not work. */
const failed = (what: string) => (e: Error) => toast(`${what} ${e.message}`, undefined, 'task-failed')
const put = (app: AppSummary, change: Parameters<typeof changeApp>[1]) => changeApp(app.id, change).then(() => readApps(), failed('Not changed.'))
const saveAs = (app: AppSummary) => appFile(app.id).then((data) => {
  const url = URL.createObjectURL(new Blob([JSON.stringify(data, null, 1)], { type: 'application/json' }))
  Object.assign(document.createElement('a'), { href: url, download: `${app.id}.demido-app.json` }).click()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}, failed('Not saved.'))

/** Opens an app: on the desktop in a window of its own, so that this one stays; else in place of this screen. */
function useOpenApp() {
  const desktop = useSetting<boolean>('appearance.desktop', true)
  const navigate = useNavigate()
  return { desktop, open: (app: AppSummary, fresh = false) => { const path = `/apps/${encodeURIComponent(app.id)}`; if (desktop) openWindow(path, { fresh }); else navigate(path) } }
}

/** What an app may ask to use, in words short enough for a row. The core's own words where there are none here. */
const NEEDS: Record<string, { icon: LucideIcon; label: string; desc: string }> = {
  storage: { icon: Database, label: 'Keep data of its own', desc: 'In Demido, for itself alone. Without it, it forgets everything when it is closed.' },
  models: { icon: Bot, label: 'Ask your models questions', desc: 'A model at a provider costs money for each. Which model it asks is in Settings.' },
  sessions: { icon: MessageSquare, label: 'Use your sessions', desc: 'See their titles, open one, or start one with words in its message box. It cannot read what was said.' },
  notify: { icon: Bell, label: 'Show notices', desc: 'In Demido’s window.' },
}
const need = (n: string) => NEEDS[n] ?? (n.startsWith('network:') ? { icon: Globe, label: `Reach ${n.slice(8)}`, desc: 'Through Demido. It can send this site what it has.' } : { icon: KeyRound, label: said(n), desc: undefined })
const NOTHING = 'It asks for nothing of yours: it can only show its page.'

/** An app's sign, on a tile of its own. */
const Tile = ({ icon, size }: { icon: string; size: 'sm' | 'md' | 'lg' }) => <span className="apps__tile-icon" data-size={size} aria-hidden="true"><Icon icon={iconOf(icon)} /></span>

/* ───────── added from a file ───────── */

/** An app file, before it is added: what it is, what it asks for (each allowed or not), and what was found in it. */
function Adding({ checked, onClose, onAdded }: { checked: Checked; onClose: () => void; onAdded: (id: string) => void }) {
  const [grant, setGrant] = useState<string[]>(checked.needs.map((n) => n.need))
  const [review, setReview] = useState<Audit>(checked.review)
  const [busy, setBusy] = useState<'asking' | 'adding' | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const app = checked.app as { name: string; description?: string; icon: string; page: string }
  const model = modelForApps()
  const during = async (what: 'asking' | 'adding', act: () => Promise<void>) => {
    setBusy(what); setProblem(null)
    try { await act() } catch (e) { setProblem((e as Error).message) } finally { setBusy(null) }
  }
  const ask = () => during('asking', async () => { setReview(await reviewApp(checked.app, model!)) })
  const add = () => during('adding', async () => {
    const added = await addApp(checked.app, grant)
    toast(`${added.name} is added, and on the dock.`, undefined, 'task-done')
    await readApps()
    onAdded(added.id)
  })
  return (
    <Dialog wide open onOpenChange={(o) => !o && onClose()} title={`Add the app “${app.name}”?`}
      text="It runs shut in, in a window of its own, and reaches nothing by itself. It may use only what you allow here, and you can take any of it back later."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy === 'adding'} onClick={() => void add()}>Add it</Button></>}>
      <div className="apps__about"><Tile icon={app.icon} size="md" /><p dir="auto"><strong>{app.name}</strong>{app.description && <span>{app.description}</span>}</p></div>
      {checked.taken && <Signal level="caution">An app like this one is here already. This one is added beside it, and the other stays as it is.</Signal>}
      {checked.needs.length ? (
        <fieldset className="apps__grants"><legend>It asks to</legend>
          {checked.needs.map((n) => <Toggle key={n.need} checked={grant.includes(n.need)} label={n.said} onChange={(on) => setGrant(on ? [...grant, n.need] : grant.filter((g) => g !== n.need))} />)}
        </fieldset>
      ) : <p className="apps__small">{NOTHING}</p>}
      <AuditShown audit={review} of="app" />
      <div className="apps__more">
        {!review.model && (model
          ? <Button size="sm" disabled={busy !== null} onClick={() => void ask()}>{busy === 'asking' ? <Glyph name="task-running" busy /> : <Icon icon={ShieldCheck} size="sm" />}{busy === 'asking' ? 'A model is reading it…' : 'Ask a model to look at it'}</Button>
          : <span className="apps__small">No model can look at it: get one in Models, or in Providers choose one or add a server of your own.</span>)}
        <details className="d-disclosure"><summary>What it is made of ({shortSize(app.page.length)})</summary><div className="d-disclosure__body"><pre className="d-code apps__page" tabIndex={0}><code>{app.page}</code></pre></div></details>
      </div>
      {problem && <Signal level="caution">{problem}</Signal>}
    </Dialog>
  )
}

/* ───────── what is asked before something goes ───────── */

type Doing = { what: 'delete' | 'empty' | 'change' | 'rename'; app: AppSummary } | { what: 'make' }

/** A name of the person's for an app. It stays when the app is changed; the app's own is there to go back to. */
function Rename({ app, onClose }: { app: AppSummary; onClose: () => void }) {
  const [name, setName] = useState(app.name)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const keep = async (to: string) => {
    setBusy(true); setProblem(null)
    try { const now = await changeApp(app.id, { name: to }); toast(`It is called ${now.name} now.`, undefined, 'task-done'); await readApps(); onClose() } catch (e) { setProblem((e as Error).message); setBusy(false) }
  }
  const mine = name.trim()
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Rename ${app.name}`}
      actions={<>{app.own_name && <Button variant="ghost" disabled={busy} onClick={() => void keep('')}>Back to “{app.own_name}”</Button>}<Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !mine || mine === app.name} onClick={() => void keep(mine)}>Rename</Button></>}>
      <label className="d-field"><span className="d-field__label">Your name for it</span><input className="d-input" value={name} maxLength={40} dir="auto" autoFocus onFocus={(e) => e.target.select()} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && mine && mine !== app.name && !busy) { e.preventDefault(); void keep(mine) } }} />
        <span className="d-field__help">On the dock, in the launcher and on its window. It stays when the app is changed.</span></label>
      {problem && <Signal level="error">{problem}</Signal>}
    </Dialog>
  )
}
/** A file that is no app, or one Demido does not take, with why. */
function NotAdded({ name, why, onAnother, onClose }: { name: string; why: string; onAnother: () => void; onClose: () => void }) {
  return <Dialog open onOpenChange={(o) => !o && onClose()} title={`“${name}” could not be added`} text={why} actions={<><Button onClick={onClose}>Close</Button><Button variant="primary" onClick={onAnother}>Choose another file…</Button></>} />
}

function Sure({ title, text, yes, act, onClose }: { title: string; text: string; yes: string; act: () => Promise<void>; onClose: () => void }) {
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const go = async () => {
    setBusy(true); setProblem(null)
    try { await act(); onClose() } catch (e) { setProblem((e as Error).message); setBusy(false) }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text} actions={<><Button onClick={onClose}>Cancel</Button><Button variant="danger" disabled={busy} onClick={() => void go()}>{yes}</Button></>}>
      {problem && <Signal level="error">{problem}</Signal>}
    </Dialog>
  )
}

const dataOf = (app: AppSummary) => `/apps/${encodeURIComponent(app.id)}/data`

/* ───────── one app ───────── */

function AppPage({ app, menu, begin, open }: { app: AppSummary; menu: MenuEntry[]; begin: (d: Doing) => void; open: () => void }) {
  return (
    <Main title={app.name} menu={menu} actions={<><Button size="sm" onClick={() => begin({ what: 'change', app })}><Icon icon={WandSparkles} size="sm" />Change…</Button><Button variant="primary" size="sm" onClick={open}><Icon icon={Play} size="sm" />Open</Button></>}>
      <Inside>
        <div className="apps__about apps__about--big"><Tile icon={app.icon} size="lg" /><p dir="auto">{app.description || 'It has no description.'}</p></div>
        <Part title="What it may use">
          {app.needs.length ? (
            <div className="d-settings">
              {app.needs.map((n) => { const { icon, label, desc } = need(n); return <SettingRow key={n} icon={icon} label={label} desc={desc}><Switch label={label} checked={app.granted.includes(n)} onChange={(on) => void put(app, { granted: on ? [...app.granted, n] : app.granted.filter((g) => g !== n) })} /></SettingRow> })}
            </div>
          ) : <p className="apps__small">{NOTHING}</p>}
        </Part>
        <Part title="Where it is">
          <div className="d-settings"><SettingRow icon={Pin} label="On the dock" desc="It is in the launcher either way."><Switch label="On the dock" checked={app.in_dock} onChange={(on) => void put(app, { in_dock: on })} /></SettingRow></div>
        </Part>
        {app.versions > 1 && <Versions app={app} />}
      </Inside>
    </Main>
  )
}

function Versions({ app }: { app: AppSummary }) {
  // A new version is another list: what was read before stays until it is there.
  const { data, error, again } = useRead<Version[]>(`apps/${app.id}/versions/${app.versions}`, () => versionsOf(app.id))
  const use = (n: number) => toVersion(app.id, n).then(() => { toast(`${app.name} is at version ${n} now.`, undefined, 'task-done'); void readApps() }, failed('Not changed.'))
  return (
    <Part title="Versions" note="Each change is a version of its own. Going back keeps the newer ones, and what the app keeps stays as it is.">
      {!data ? (error ? <Signal level="error" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>Its versions could not be read. {error}</Signal> : <Skeleton rows={2} />) : (
        <div className="d-settings">
          <Some of={data} first={30}>{(v) => (
            <SettingRow key={v.n} label={`Version ${v.n}`} desc={<>{v.name !== app.name && <><bdi>{v.name}</bdi> · </>}{shortSize(v.size)} · {v.needs.length ? `asks for ${plural(v.needs.length, 'thing')}` : 'asks for nothing'}</>}>
              {v.n === app.version ? <span className="d-badge">In use</span> : <Button size="sm" onClick={() => void use(v.n)}>Use this one</Button>}
            </SettingRow>
          )}</Some>
        </div>
      )}
    </Part>
  )
}

function Details({ app, begin }: { app: AppSummary; begin: (d: Doing) => void }) {
  const { data: kept } = useRead<string[]>(app.granted.includes('storage') ? dataOf(app) : null)
  return (
    <>
      <Fold id="apps.facts" title="About">
        <FactList>
          <Fact name="Version">{app.versions > 1 ? `${app.version} of ${app.versions}` : app.version}</Fact>
          {app.own_name && <Fact name="Calls itself">{app.own_name}</Fact>}
          {app.from && <Fact name="From">{`${app.from.charAt(0).toUpperCase()}${app.from.slice(1)}`}</Fact>}
          <Fact name="Added" title={longTime(app.added_at)}>{shortTime(app.added_at)}</Fact>
          {app.changed_at !== app.added_at && <Fact name="Changed" title={longTime(app.changed_at)}>{shortTime(app.changed_at)}</Fact>}
          {app.width && app.height && <Fact name="Made for">{app.width} × {app.height}</Fact>}
        </FactList>
      </Fold>
      {kept && (
        <Fold id="apps.data" title="What it keeps" end={kept.length || undefined}>
          {kept.length ? <><p className="apps__small apps__keys" dir="auto">{kept.slice(0, 12).join(', ')}{kept.length > 12 ? `, and ${kept.length - 12} more` : ''}</p><div><Button size="sm" onClick={() => begin({ what: 'empty', app })}><Icon icon={Eraser} size="sm" />Delete it…</Button></div></> : <p className="apps__small">Nothing yet.</p>}
        </Fold>
      )}
    </>
  )
}

/* ───────── all of them ───────── */

function Library({ apps, onChoose, menuOf, open }: { apps: AppSummary[]; onChoose: (id: string) => void; menuOf: (a: AppSummary) => MenuEntry[]; open: (a: AppSummary) => void }) {
  return (
    <ul className="apps__grid">
      <Some of={apps} first={60}>{(a) => (
        <ContextMenu key={a.id} items={menuOf(a)}>
          <li className="apps__tile">
            <button type="button" className="apps__tile-what" onClick={() => onChoose(a.id)} onDoubleClick={() => open(a)}>
              <Tile icon={a.icon} size="md" />
              <strong dir="auto">{a.name}</strong>
              <span dir="auto">{a.description || 'It has no description.'}</span>
            </button>
            <Button size="sm" className="apps__tile-open" aria-label={`Open ${a.name}`} onClick={() => open(a)}>Open</Button>
          </li>
        </ContextMenu>
      )}</Some>
    </ul>
  )
}

function Manager() {
  const list = useApps((s) => s.list)
  const unread = useApps((s) => s.failed)
  const [chosen, setChosen] = useState<string | null>(null)
  const [checked, setChecked] = useState<Checked | null>(null)
  const [doing, setDoing] = useState<Doing | null>(null)
  const [refused, setRefused] = useState<{ name: string; why: string } | null>(null)
  const [q, setQ] = useSearched()
  const { desktop, open } = useOpenApp()
  const file = useRef<HTMLInputElement>(null)
  const pick = async (f: File) => {
    try { setChecked(await checkApp(await readAppFile(f))) } catch (e) { setRefused({ name: f.name, why: (e as Error).message }) }
  }
  const app = list?.find((a) => a.id === chosen) ?? null
  const needle = q.trim()
  const found = list && (needle ? list.map((a) => [answers(needle, a.name, `${a.own_name ?? ''} ${a.description} ${a.from}`), a] as const).filter(([n]) => n).sort(([a], [b]) => b - a).map(([, a]) => a) : list)

  const menuOf = (a: AppSummary): MenuEntry[] => [
    { label: 'Open', lead: <Icon icon={Play} />, onSelect: () => open(a) },
    ...(desktop ? [{ label: 'Open another window', lead: <Icon icon={Copy} />, onSelect: () => open(a, true) }] : []),
    { label: 'Change…', lead: <Icon icon={WandSparkles} />, onSelect: () => setDoing({ what: 'change', app: a }) },
    { label: 'Rename…', lead: <Icon icon={PenLine} />, onSelect: () => setDoing({ what: 'rename', app: a }) },
    { label: a.in_dock ? 'Take off the dock' : 'Put on the dock', lead: <Icon icon={a.in_dock ? PinOff : Pin} />, onSelect: () => void put(a, { in_dock: !a.in_dock }) },
    { label: 'Save as a file', lead: <Icon icon={Download} />, onSelect: () => void saveAs(a) },
    { kind: 'sep' },
    { label: 'Delete…', lead: <Icon icon={Trash2} />, danger: true, onSelect: () => setDoing({ what: 'delete', app: a }) },
  ]
  const make = () => setDoing({ what: 'make' })
  const addFile = () => file.current?.click()
  const nothing: ReactNode = !list ? (unread ? <Signal level="error" actions={<Button size="sm" onClick={() => void readApps()}>Try again</Button>}>Your apps could not be read: Demido did not answer.</Signal> : <Skeleton rows={5} lead />) : null

  return (
    <Screen name="apps" className="apps" place={app?.id ?? (chosen === '' ? 'all' : undefined)} start="list" details={app && <Details key={app.id} app={app} begin={setDoing} />} detailsTitle="Details">
      <Side icon={LayoutGrid} title="Apps" find={<Find value={q} onChange={setQ} label="Search apps" onEnter={() => { if (found?.length) setChosen(found[0].id) }} />}
        actions={<>
          <Tip label="Make an app"><Button size="sm" variant="ghost" iconOnly aria-label="Make an app" onClick={make}><Icon icon={Plus} /></Button></Tip>
          <Tip label="Add an app file"><Button size="sm" variant="ghost" iconOnly aria-label="Add an app file" onClick={addFile}><Icon icon={FileUp} /></Button></Tip>
        </>}>
        <FromTop words={needle} />
        <StayInList left={list?.length ?? 0} />
        {(nothing && (unread ? <OnlyNarrow>{nothing}</OnlyNarrow> : nothing)) ?? (
          <List label="Apps">
            {!needle && <Place icon={LayoutGrid} name="All apps" count={list!.length} current={!app} onSelect={() => setChosen('')} />}
            {found!.length > 0 && <div className="apps__line" role="presentation" />}
            <Some key={needle} of={found!} open={(a) => a.id === app?.id}>{(a) => <Row key={a.id} lead={<Tile icon={a.icon} size="sm" />} title={a.name} sub={a.description || undefined} current={a.id === app?.id} menu={menuOf(a)} onSelect={() => setChosen(a.id)} onDoubleClick={() => open(a)} />}</Some>
            {!list!.length && <OnlyNarrow><Empty compact icon={LayoutGrid} title="No apps yet" text="Say what you want, and a model makes it." action={<Button size="sm" onClick={make}>Make an app…</Button>} /></OnlyNarrow>}
            {needle && list!.length > 0 && !found!.length && <Empty compact icon={SearchX} title={`No app answers to “${needle}”`} action={<Button size="sm" onClick={() => setQ('')}>Show all apps</Button>} />}
          </List>
        )}
      </Side>
      {app ? <AppPage key={app.id} app={app} menu={menuOf(app)} begin={setDoing} open={() => open(app)} /> : (
        <Main title="All apps">
          <Inside wide>
            {nothing ?? (list!.length ? <Library apps={list!} onChoose={setChosen} menuOf={menuOf} open={open} /> : (
              <Empty icon={LayoutGrid} title="No apps yet" text="Say what you want, such as an app that tracks your habits, and a model makes it. You are asked before it may use anything of yours, and then it is on the dock."
                action={<span className="apps__two"><Button variant="primary" onClick={make}><Icon icon={Plus} size="sm" />Make an app…</Button><Button onClick={addFile}><Icon icon={FileUp} size="sm" />Add an app file…</Button></span>} />
            ))}
          </Inside>
        </Main>
      )}
      <input ref={file} type="file" accept=".json,application/json" hidden aria-label="An app file" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) void pick(f) }} />
      {checked && <Adding checked={checked} onClose={() => setChecked(null)} onAdded={(id) => { setChecked(null); setQ(''); setChosen(id) }} />}
      {refused && <NotAdded {...refused} onClose={() => setRefused(null)} onAnother={() => { setRefused(null); addFile() }} />}
      {doing?.what === 'rename' && <Rename app={doing.app} onClose={() => setDoing(null)} />}
      {doing?.what === 'make' && <Asking onClose={() => setDoing(null)} />}
      {doing?.what === 'change' && <Asking app={doing.app} onClose={() => setDoing(null)} />}
      {doing?.what === 'delete' && <Sure title={`Delete ${doing.app.name}?`} text="Every version of it, and the data it keeps, are deleted from this computer. This cannot be undone. To have it again later, save it as a file first." yes="Delete" onClose={() => setDoing(null)}
        act={async () => { const { app: a } = doing; await removeApp(a.id); toast(`${a.name} is deleted.`, undefined, 'task-done'); await readApps() }} />}
      {doing?.what === 'empty' && <Sure title={`Delete what ${doing.app.name} keeps?`} text="It starts afresh, as on its first day. This cannot be undone. If it is open, close it first: it may write what it still has in it." yes="Delete" onClose={() => setDoing(null)}
        act={async () => {
          const path = dataOf(doing.app)
          try { for (const key of await coreGet<string[]>(path)) await coreSend('DELETE', `${path}/${encodeURIComponent(key)}`) } finally { refresh(path) }
          toast(`What ${doing.app.name} kept is deleted.`, undefined, 'task-done')
        }} />}
    </Screen>
  )
}

function Running() {
  const { id = '' } = useParams()
  const list = useApps((s) => s.list)
  const unread = useApps((s) => s.failed)
  const app = list?.find((a) => a.id === id)
  const navigate = useNavigate()
  if (!list) return unread ? <Empty icon={AppWindow} title="It could not be opened" text="Demido did not answer." action={<Button onClick={() => void readApps()}>Try again</Button>} /> : <p className="app-empty"><Glyph name="task-running" busy /> Opening…</p>
  if (!app) return <Empty icon={AppWindow} title="That app is not here" text="It was deleted, or it was never added." action={<Button onClick={() => navigate('/apps')}>All apps</Button>} />
  return <AppFrame app={app} />
}

/** Given out, so that a change to this file is drawn (`app/swap.tsx` puts one in the place of a component a file exports). */
export function AppsPage() {
  useEffect(() => watchApps(), [])
  return (
    <Routes>
      <Route path=":id" element={<Running />} />
      <Route path="*" element={<Manager />} />
    </Routes>
  )
}

export const feature: Feature = { id: 'apps', title: 'Apps', icon: LayoutGrid, group: 'apps', order: 0, path: 'apps', Page: AppsPage, nav: [{ title: 'Apps', icon: LayoutGrid, path: 'apps' }] }
