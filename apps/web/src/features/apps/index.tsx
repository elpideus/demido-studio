/* Apps (DECISIONS I14 to I16; research note 48, wave F): windows a model makes when the person asks ("make me an app
   that…"), or the person adds from a file. Each is in the dock with an icon of its own and runs in a frame of no origin
   of its own (`frame.tsx`). Here: every app, what it may use (each grant can be taken back), its versions (any can be
   gone back to), saving it as a file to share, and adding one from a file, looked at first by Demido's code and, when
   asked, by one of the person's models. */
import { useEffect, useRef, useState } from 'react'
import { Route, Routes, useNavigate, useParams } from 'react-router'
import { AppWindow, Download, FileUp, History, LayoutGrid, Play, ShieldCheck, Trash2 } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { useCore } from '@/data/core'
import { addApp, appFile, changeApp, checkApp, iconOf, modelForApps, readApps, removeApp, reviewApp, said, toVersion, useApps, versionsOf, watchApps, type AppSummary, type Checked, type Version } from '@/data/apps'
import { toast } from '@/data/toasts'
import { AuditShown, type Audit } from '@/desktop/audit'
import { Button, ContextMenu, Dialog, Empty, Glyph, Icon, Signal, Tip, Toggle, type MenuEntry } from '@/ui'
import { AppFrame } from './frame'

const when = (ms: number) => new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' })
const saveAs = (name: string, data: unknown) => {
  const url = URL.createObjectURL(new Blob([JSON.stringify(data, null, 1)], { type: 'application/json' }))
  const a = Object.assign(document.createElement('a'), { href: url, download: `${name}.demido-app.json` })
  a.click()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}

/** An app file, before it is added: what it is, what it asks for (each granted or not), and how it was looked at. */
function Adding({ checked, onClose }: { checked: Checked; onClose: () => void }) {
  const [grant, setGrant] = useState<string[]>(checked.needs.map((n) => n.need))
  const [review, setReview] = useState<Audit>(checked.review)
  const [asking, setAsking] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const app = checked.app as { name: string; description?: string; icon: string; page: string }
  const model = modelForApps()
  const ask = async () => {
    if (!model) return
    setAsking(true)
    try { setReview(await reviewApp(checked.app, model)) } catch (e) { setProblem((e as Error).message) } finally { setAsking(false) }
  }
  const add = async () => {
    try {
      const added = await addApp(checked.app, grant)
      toast(`${added.name} added: it is in the dock.`, undefined, 'task-done')
      void readApps()
      onClose()
    } catch (e) { setProblem((e as Error).message) }
  }
  return (
    <Dialog wide open onOpenChange={(o) => !o && onClose()} title={`Add the app “${app.name}”?`}
      text="It runs in a frame of its own in Demido's window, and can reach nothing by itself. It may use only what you grant it here, and you can take any of it back later."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" onClick={() => void add()}>Add it</Button></>}>
      <div className="apps__adding">
        <div className="apps__who"><span className="apps__icon"><Icon icon={iconOf(app.icon)} size="lg" /></span><span><strong>{app.name}</strong>{app.description && <span className="apps__sub">{app.description}</span>}</span></div>
        {checked.taken && <Signal level="caution">An app with the same id is here already: this one is added beside it, under another id.</Signal>}
        {checked.needs.length ? (
          <fieldset className="apps__grants"><legend>It asks to</legend>
            {checked.needs.map((n) => <Toggle key={n.need} checked={grant.includes(n.need)} label={n.said} onChange={(on) => setGrant(on ? [...grant, n.need] : grant.filter((g) => g !== n.need))} />)}
          </fieldset>
        ) : <p className="apps__sub">It asks for nothing of Demido's: it can only show its page.</p>}
        <AuditShown audit={review} of="app" />
        <div className="apps__acts">
          {!review.model && (model
            ? <Button size="sm" disabled={asking} onClick={() => void ask()}>{asking ? <Glyph name="task-running" busy /> : <Icon icon={ShieldCheck} size="sm" />}{asking ? 'A model is reading it…' : 'Ask a model to look at it'}</Button>
            : <span className="apps__sub">No model to ask: load one on the Models screen, or choose one at a provider.</span>)}
          <details className="d-disclosure"><summary>Its page ({Math.round(app.page.length / 1024)} kB)</summary><div className="d-disclosure__body"><pre className="d-code apps__page"><code>{app.page}</code></pre></div></details>
        </div>
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}

/** One app: what it may use, its versions, and what can be done with it. */
function Detail({ app }: { app: AppSummary }) {
  const navigate = useNavigate()
  const [versions, setVersions] = useState<Version[] | null>(null)
  const [deleting, setDeleting] = useState(false)
  useEffect(() => { versionsOf(app.id).then(setVersions, () => setVersions([])) }, [app.id, app.version, app.versions])
  const grant = (need: string, on: boolean) => void changeApp(app.id, { granted: on ? [...app.granted, need] : app.granted.filter((g) => g !== need) }).then(() => readApps(), (e: Error) => toast(`Not changed. ${e.message}`, undefined, 'task-failed'))
  return (
    <div className="apps__detail">
      <header className="apps__who apps__who--big">
        <span className="apps__icon apps__icon--big"><Icon icon={iconOf(app.icon)} size="xl" /></span>
        <span className="apps__words"><span className="d-type-title-3">{app.name}</span><span className="apps__sub">{app.description || 'No description.'}</span><span className="apps__sub">Version {app.version}{app.versions > 1 ? ` of ${app.versions}` : ''} · {app.from} · {when(app.added_at)}</span></span>
        <Button variant="primary" onClick={() => navigate(`/apps/${encodeURIComponent(app.id)}`)}><Icon icon={Play} size="sm" />Open</Button>
      </header>
      <section className="apps__section">
        <h3 className="apps__label">It may</h3>
        {app.needs.length ? app.needs.map((n) => <Toggle key={n} checked={app.granted.includes(n)} label={said(n)} onChange={(on) => grant(n, on)} />) : <p className="apps__sub">It asks for nothing of Demido's: it can only show its page.</p>}
        <Toggle checked={app.in_dock} label="In the dock" onChange={(on) => void changeApp(app.id, { in_dock: on }).then(() => readApps())} />
      </section>
      <section className="apps__section">
        <h3 className="apps__label">Versions</h3>
        {!versions ? <p className="apps__sub"><Glyph name="task-running" busy /> Reading…</p> : (
          <ul className="d-list apps__versions">
            {versions.map((v) => (
              <li key={v.n} className="d-row">
                <span className="d-row__lead"><Icon icon={History} size="sm" /></span>
                <span className="d-row__text"><span className="d-row__title">Version {v.n}{v.n === app.version ? ' · in use' : ''}</span><span className="d-row__sub">{v.name} · {Math.max(1, Math.round(v.size / 1024))} kB{v.needs.length ? ` · asks for ${v.needs.length}` : ''}</span></span>
                {v.n !== app.version && <Button size="sm" variant="ghost" onClick={() => void toVersion(app.id, v.n).then(() => { toast(`${app.name} is at version ${v.n} again.`); void readApps() }, (e: Error) => toast(e.message, undefined, 'task-failed'))}>Use this one</Button>}
              </li>
            ))}
          </ul>
        )}
      </section>
      <div className="apps__acts">
        <Button size="sm" onClick={() => void appFile(app.id).then((f) => saveAs(app.id, f))}><Icon icon={Download} size="sm" />Save as a file</Button>
        <Button size="sm" variant="ghost" onClick={() => setDeleting(true)}><Icon icon={Trash2} size="sm" />Delete</Button>
      </div>
      {deleting && (
        <Dialog open onOpenChange={(o) => !o && setDeleting(false)} title={`Delete ${app.name}?`} text={`Every version of it, and the data it keeps, are deleted from this computer.`}
          actions={<><Button onClick={() => setDeleting(false)}>Cancel</Button><Button variant="danger" onClick={() => void removeApp(app.id).then(() => { toast(`${app.name} deleted.`); void readApps(); navigate('/apps') })}>Delete</Button></>} />
      )}
    </div>
  )
}

function Manager() {
  const list = useApps((s) => s.list)
  const failed = useApps((s) => s.failed)
  const navigate = useNavigate()
  const [chosen, setChosen] = useState<string | null>(null)
  const [checked, setChecked] = useState<Checked | null>(null)
  const file = useRef<HTMLInputElement>(null)
  const pick = async (f: File) => {
    try {
      const text = await f.text()
      setChecked(await checkApp(JSON.parse(text)))
    } catch (e) {
      toast(`That is not an app file. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const shown = list?.find((a) => a.id === chosen) ?? list?.[0] ?? null
  return (
    <div className="app-split apps">
      <aside className="app-side" aria-label="Apps">
        <div className="app-side__head">
          <span className="d-type-headline">Apps</span>
          <Tip label="Add an app file"><Button size="sm" variant="ghost" iconOnly aria-label="Add an app file" onClick={() => file.current?.click()}><Icon icon={FileUp} size="sm" /></Button></Tip>
          <input ref={file} type="file" accept=".json,application/json" hidden onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) void pick(f) }} />
        </div>
        <div className="app-side__scroll">
          {!list ? <p className="app-empty">{failed ? "Demido's core is not answering." : <><Glyph name="task-running" busy /> Reading the apps…</>}</p> : !list.length ? <p className="app-empty">No apps yet.</p> : (
            <ul className="d-list">
              {list.map((a) => {
                const menu: MenuEntry[] = [{ label: 'Open', onSelect: () => navigate(`/apps/${encodeURIComponent(a.id)}`) }, { label: 'Save as a file', onSelect: () => void appFile(a.id).then((f) => saveAs(a.id, f)) }]
                return (
                  <li key={a.id}>
                    <ContextMenu items={menu}>
                      <button type="button" className="d-row apps__row" aria-current={shown?.id === a.id ? 'true' : undefined} onClick={() => setChosen(a.id)} onDoubleClick={() => navigate(`/apps/${encodeURIComponent(a.id)}`)}>
                        <span className="d-row__lead"><Icon icon={iconOf(a.icon)} size="sm" /></span>
                        <span className="d-row__text"><span className="d-row__title">{a.name}</span><span className="d-row__sub">{a.granted.length ? `May ${a.granted.length === 1 ? 'use one thing' : `use ${a.granted.length} things`}` : 'Its page only'} · v{a.version}</span></span>
                      </button>
                    </ContextMenu>
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </aside>
      <main className="apps__main">
        {shown ? <Detail key={shown.id} app={shown} /> : (
          <Empty icon={LayoutGrid} title="Apps a model makes for you" text={<>Ask a model in a session for one: “make me an app that tracks my habits”. It is made, looked at, and asks you for what it needs; then it is in the dock. Or add an app file someone shared.</>}
            action={<Button onClick={() => file.current?.click()}><Icon icon={FileUp} size="sm" />Add an app file</Button>} />
        )}
      </main>
      {checked && <Adding checked={checked} onClose={() => setChecked(null)} />}
    </div>
  )
}

function Running() {
  const { id = '' } = useParams()
  const app = useApps((s) => s.list?.find((a) => a.id === id))
  const list = useApps((s) => s.list)
  const navigate = useNavigate()
  if (!list) return <p className="app-empty"><Glyph name="task-running" busy /> Opening…</p>
  if (!app) return <Empty icon={AppWindow} title="That app is not here" text="It was deleted, or it was never added." action={<Button onClick={() => navigate('/apps')}>All apps</Button>} />
  return <AppFrame app={app} />
}

function AppsPage() {
  const core = useCore()
  useEffect(() => watchApps(), [])
  if (core.state !== 'ready') return <Empty icon={LayoutGrid} title="Apps need Demido running" text="They are kept by Demido's core, on the computer it runs on." />
  return (
    <Routes>
      <Route path=":id" element={<Running />} />
      <Route path="*" element={<Manager />} />
    </Routes>
  )
}

export const feature: Feature = { id: 'apps', title: 'Apps', icon: LayoutGrid, group: 'apps', order: 0, path: 'apps', Page: AppsPage, nav: [{ title: 'Apps', icon: LayoutGrid, path: 'apps' }] }
