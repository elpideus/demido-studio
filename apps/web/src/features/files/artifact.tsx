/* An artifact: a file a model gave in the session, with every version (DECISIONS Q10 to Q14). Shown as what
   it is, at any of its versions, and downloaded under its name. A page in it runs its scripts, in a frame of
   no address with every connection shut (Q15); a drawing (SVG) is shown as a picture, in which it runs
   nothing. */
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { Copy, Download, Ellipsis, FileCode, FileText, FolderInput, Image, PenLine } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { keepAsFile, listArtifacts, putIntoFolder, readArtifact, readVersion, versionFileUrl, type Artifact, type ArtifactShownAs, type Version, type VersionFacts } from '@/data/artifacts'
import { CoreProblem } from '@/data/core'
import { draftOf, useDraft } from '@/data/drafts'
import { useHolds } from '@/data/holds'
import { useFolderTick, type FolderEntry } from '@/data/session-files'
import { toast } from '@/data/toasts'
import { insert } from '@/features/sessions/draft'
import { Button, Dialog, Glyph, Icon, Menu, Signal, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { longTime, plural, shortSize, shortTime } from '@/ui/format'
import { DESKTOPS, pressedIn } from '@/ui/keys'
import { List, Row } from '@/ui/list'
import { Chart } from '@/ui/chart'
import { CHART } from './kinds'
import { madeAnew } from './made'
import { Reading } from './reading'
import { ViewMenu, type View } from './viewer'

const Code = lazy(() => import('./code'))

export const ARTIFACT_SIGN: Record<ArtifactShownAs, LucideIcon> = { markdown: FileText, html: FileCode, svg: Image, text: FileCode }

/** A session's artifacts, read again when a tool was used in it (the model may have given another). */
export function useArtifacts(session: string | undefined): Artifact[] | null {
  const tick = useFolderTick(session ?? '')
  // Whose list it is: another session's is not shown while this one's is read.
  const [read, setRead] = useState<{ session: string; list: Artifact[] } | null>(null)
  useEffect(() => {
    if (!session) return
    let alive = true
    listArtifacts(session).then((list) => { if (alive) setRead({ session, list }) }, () => { if (alive) setRead({ session, list: [] }) })
    return () => { alive = false }
  }, [session, tick])
  return session && read?.session === session ? read.list : null
}

export function ArtifactList({ artifacts, open, onOpen }: { artifacts: Artifact[]; open: string | null; onOpen: (a: Artifact) => void }) {
  return (
    <List label="Files the model gave you">
      {artifacts.map((a) => (
        <Row key={a.id} lead={<Icon icon={ARTIFACT_SIGN[a.shown_as]} />} title={a.name} end={a.versions > 1 ? plural(a.versions, 'version') : undefined} current={a.id === open} onSelect={() => onOpen(a)} opens={false} menu={[
          { label: 'Open', lead: <Icon icon={ARTIFACT_SIGN[a.shown_as]} size="sm" />, onSelect: () => onOpen(a) },
          { label: 'Copy the name', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(a.name) },
          { label: 'Download', lead: <Icon icon={Download} size="sm" />, onSelect: () => take(a.session_id, a.id, a.versions, a.name) },
        ]} />
      ))}
    </List>
  )
}

/** Saves a version to where the browser keeps what it is given. */
export function take(session: string, id: string, n: number, name: string) {
  const a = document.createElement('a')
  a.href = versionFileUrl(session, id, n)
  a.download = name
  a.click()
}

/** A drawing, as a picture: an SVG in an image runs nothing. */
function Drawing({ text, name }: { text: string; name: string }) {
  const url = useMemo(() => URL.createObjectURL(new Blob([text], { type: 'image/svg+xml' })), [text])
  useEffect(() => () => URL.revokeObjectURL(url), [url])
  return <div className="files__media"><img src={url} alt={name} /></div>
}

/** One showing of a page: the core's frame (`/page-frame`, its own policy), handed the text once, when it
    has loaded. The frame has no address of its own, so the text is sent to it without naming one; before
    its first load nothing else can be in it. */
function PageFrame({ text, title, onFault }: { text: string; title: string; onFault: (says: string) => void }) {
  const given = useRef(false), frame = useRef<HTMLIFrameElement>(null), fault = useRef(onFault)
  fault.current = onFault
  useEffect(() => {
    const el = frame.current, win = el?.ownerDocument.defaultView
    if (!el || !win) return
    const heard = (e: MessageEvent) => {
      if (e.source !== el.contentWindow) return
      if (e.data?.demidoKey) pressedIn(el, e.data.demidoKey)
      else if (typeof e.data?.fault === 'string') fault.current(e.data.fault.slice(0, 300))
    }
    win.addEventListener('message', heard)
    return () => win.removeEventListener('message', heard)
  }, [])
  return (
    <iframe ref={frame} className="files__frame" title={title} src="/page-frame" sandbox="allow-scripts" referrerPolicy="no-referrer"
      onLoad={(e) => {
        if (given.current) return
        given.current = true
        e.currentTarget.contentWindow?.postMessage({ page: text, keys: DESKTOPS }, '*')
      }} />
  )
}

/** A page a model gave, running (DECISIONS Q15). While it is edited, it is shown again once the typing
    stops for a moment, in a new frame: a page that ran is never handed a second text. What does not work in it is said
    under it, in its own words; `onMend` asks the model with them. */
function RunningPage({ text, title, onMend }: { text: string; title: string; onMend: ((says: string) => void) | null }) {
  const [shown, setShown] = useState({ text, n: 0 })
  const [fault, setFault] = useState<{ of: number; says: string } | null>(null)
  useEffect(() => {
    if (text === shown.text) return
    const t = window.setTimeout(() => setShown((s) => ({ text, n: s.n + 1 })), 400)
    return () => window.clearTimeout(t)
  }, [text, shown.text])
  return (
    <div className="files__running">
      <p className="d-type-caption d-text-tertiary files__running-note">This page runs its scripts, shut off from the internet. A running page may still find a way to send out what it holds, so one with something private in it is better read as its source.</p>
      <PageFrame key={shown.n} text={shown.text} title={title} onFault={(says) => setFault({ of: shown.n, says })} />
      {fault?.of === shown.n && (
        <Signal level="caution" actions={<>{onMend && <Button size="sm" onClick={() => { onMend(fault.says); setFault(null) }}>Ask to mend it</Button>}<Button size="sm" variant="ghost" onClick={() => setFault(null)}>Hide</Button></>}>
          Something in this page does not work. It says: “<bdi>{fault.says}</bdi>”
        </Signal>
      )}
    </div>
  )
}

/** Puts a version into the session's folder, as a file of its own on disk. A file that is there is replaced
    only when the person says so. */
function IntoFolder({ session, artifact, n, onPut, onClose }: { session: string; artifact: Artifact; n: number; onPut: (e: FolderEntry) => void; onClose: () => void }) {
  const [path, setPath] = useState(artifact.name)
  const [there, setThere] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const put = async (replace: boolean) => {
    if (!path.trim()) return
    try {
      const entry = await putIntoFolder(session, artifact.id, n, path.trim(), replace)
      onClose()
      onPut(entry)
    } catch (e) {
      if (e instanceof CoreProblem && e.status === 409) setThere(true)
      else setProblem((e as Error).message)
    }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Put it in the session's folder"
      text={`Version ${n} of ${artifact.name}, as a file of its own in the folder. The file the model gave stays here too.`}
      actions={<><Button onClick={onClose}>Cancel</Button>{there
        ? <Button variant="danger" onClick={() => void put(true)}>Replace the file</Button>
        : <Button variant="primary" disabled={!path.trim()} onClick={() => void put(false)}>Put it there</Button>}</>}>
      <form onSubmit={(e) => { e.preventDefault(); void put(false) }}>
        <label className="d-field"><span className="d-field__label">Where, in the folder</span><input className="d-input d-input--mono" autoFocus value={path} onChange={(e) => { setPath(e.target.value); setThere(false) }} /></label>
        {there && <Signal level="caution">There is a file {path.trim()} in the folder already. Replacing it loses what it holds now; or give another name.</Signal>}
        {problem && <Signal level="caution">{problem}</Signal>}
      </form>
    </Dialog>
  )
}

/** What an artifact gives to what stands around it: the page of Files, or the small bar beside a conversation. */
export interface ArtifactParts {
  /** Null: not read yet, or not to be read. */
  artifact: Artifact | null
  n: number
  versions: VersionFacts[]
  onVersion: (n: number) => void
  state: string
  views: { value: View; options: { value: View; label: string }[]; onChange: (v: View) => void } | null
  editing: boolean
  onEdit: () => void
  onCancel: () => void
  /** Saves the edit as a new version, when there is one to save. */
  save: (() => void) | null
  menu: MenuEntry[]
  notice: ReactNode
  body: ReactNode
}

/** One artifact, at the version asked for; with none asked, its last, and the next one when the model gives it.
    In a session with a folder, it can be put there (`onPut` opens the file it became). */
export function ArtifactView({ session, id, n: asked, folder, onPut, frame = (parts) => <Bar parts={parts} /> }: { session: string; id: string; n?: number; folder: string | null; onPut: (e: FolderEntry) => void; frame?: (parts: ArtifactParts) => ReactNode }) {
  const tick = useFolderTick(session)
  const [facts, setFacts] = useState<{ artifact: Artifact; versions: VersionFacts[] } | null>(null)
  // The person's own edit, from the version it was begun on: saved, it is a new version, and the model's stays. Kept until
  // then, whatever else is opened meanwhile.
  const name = `artifact/${session}/${id}`
  const [written, keep] = useDraft<{ from: number; text: string } | null>(name, null)
  const [editing, setEditing] = useState(written !== null)
  // `null`: the last version, whichever that is.
  const [n, setN] = useState<number | null>(written?.from ?? asked ?? null)
  const [version, setVersion] = useState<Version | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [view, setView] = useState<View>('preview')
  const [putting, setPutting] = useState(false)
  const [saving, setSaving] = useState(false)
  const [refused, setRefused] = useState<string | null>(null)
  const flush = useRef<(() => void) | null>(null)
  useHolds(() => { flush.current?.(); return editing && draftOf(name, null) ? 'typed' : null })
  useEffect(() => {
    let alive = true
    readArtifact(session, id).then((f) => { if (alive) { setFacts(f); setError(null) } }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [session, id, tick])
  const last = facts?.artifact.versions ?? null
  const shown = n ?? last
  useEffect(() => {
    if (shown === null) return
    let alive = true
    readVersion(session, id, shown).then((v) => { if (alive) setVersion(v) }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [session, id, shown])

  const none = { artifact: facts?.artifact ?? null, n: shown ?? 0, versions: facts?.versions ?? [], onVersion: () => {}, state: '', views: null, editing: false, onEdit: () => {}, onCancel: () => {}, save: null, menu: [], notice: null }
  if (error) return <>{frame({ ...none, body: <div className="files__preview"><Signal level="caution">{error}</Signal></div> })}</>
  if (!facts || !version || version.n !== shown) return <>{frame({ ...none, body: <p className="app-empty files__reading"><Glyph name="task-running" busy /> Reading…</p> })}</>
  const a = facts.artifact
  const chart = CHART.test(a.name)
  const previewable = a.shown_as !== 'text' || chart
  const panes = previewable ? view : 'source'
  const text = (editing ? written?.text : null) ?? version.text
  const edit = () => { setEditing(true); if (previewable) setView('split') }
  // The words wait in the session's message box: the person sends them, or not.
  const mend = (says: string) => { insert(session, `Something in ${a.name} does not work. As it runs, it says: “${says}”. Find out why, and mend it.`); toast('It is in the session’s message box.') }
  const save = async () => {
    flush.current?.()
    const now = draftOf<typeof written>(name, null)
    if (!editing || saving || !now) return
    setSaving(true)
    setRefused(null)
    try {
      await keepAsFile(session, a.name, now.text)
      void madeAnew(session)
      flush.current?.()
      // What was typed while it was saved is an edit still.
      if (draftOf<typeof written>(name, null) === now) { keep(null); setEditing(false) }
      setN(null)
    } catch (e) {
      setRefused((e as Error).message)
    } finally {
      setSaving(false)
    }
  }
  return <>{frame({
    artifact: a, n: version.n, versions: facts.versions, onVersion: (v) => setN(v === last ? null : v),
    state: saving ? 'Saving…' : editing && written ? 'Not saved' : '',
    views: previewable ? { value: view, onChange: setView, options: [{ value: 'preview', label: chart ? 'Drawn' : a.shown_as === 'html' ? 'As a page' : a.shown_as === 'svg' ? 'As a picture' : 'As it reads' }, { value: 'split', label: 'Side by side' }, { value: 'source', label: 'Source' }] } : null,
    editing,
    onEdit: edit,
    onCancel: () => { flush.current?.(); keep(null); setEditing(false); setRefused(null) },
    save: editing && !saving && written ? () => void save() : null,
    menu: [
      ...(!editing ? [{ label: 'Edit it', hint: 'as a new version', lead: <Icon icon={PenLine} size="sm" />, onSelect: edit }] : []),
      ...(folder ? [{ label: "Put it in the session's folder…", lead: <Icon icon={FolderInput} size="sm" />, onSelect: () => setPutting(true) }] : []),
      { label: 'Download', lead: <Icon icon={Download} size="sm" />, onSelect: () => take(session, id, version.n, a.name) },
      { label: 'Copy its text', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(text) },
      { label: 'Copy the name', onSelect: () => void copyText(a.name) },
    ],
    notice: refused ? <div className="files__notice"><Signal level="error">It was not saved: {refused}</Signal></div> : null,
    body: <>
      <div className="files__panes" data-view={panes === 'source' ? 'edit' : panes === 'preview' ? 'preview' : 'split'}>
        <Suspense fallback={<p className="app-empty files__edit"><Glyph name="task-running" busy /> Opening…</p>}>
          <Code key={`${id}:${version.n}:${editing ? 'edit' : 'read'}`} name={a.name} text={text} readOnly={!editing} wrap={a.shown_as === 'markdown'}
            onChange={(t) => { if (editing) keep(t === version.text ? null : { from: version.n, text: t }) }} onSave={() => void save()} flush={flush} />
        </Suspense>
        {previewable && (a.shown_as === 'html' ? <div className="files__preview files__preview--whole"><RunningPage key={`${a.id}:${version.n}`} text={text} title={`${a.name}, as a page`} onMend={editing ? null : mend} /></div>
          : <div className="files__preview" tabIndex={0} aria-label={`${a.name}, as it reads`}>{a.shown_as === 'svg' ? <Drawing text={text} name={a.name} /> : <div className="files__reading-width">{chart ? <Chart source={text} /> : <Reading text={text} />}</div>}</div>)}
      </div>
      {putting && <IntoFolder session={session} artifact={a} n={version.n} onPut={onPut} onClose={() => setPutting(false)} />}
    </>,
  })}</>
}

/** Which version is shown, where there is no room for a list of them. */
function Bar({ parts }: { parts: ArtifactParts }) {
  const { artifact: a, versions, n } = parts, made = versions.find((v) => v.n === n), last = versions.at(-1)?.n
  return (
    <section className="files__bared" data-notice={parts.notice ? '' : undefined} aria-label={a ? `${a.name}, a file the model gave you` : 'A file the model gave you'}>
      <header className="files__bared-head">
        <span className="files__bared-facts" title={made ? `Made ${longTime(made.made_at)}` : undefined} aria-live="polite">{parts.state || (made ? `${shortSize(made.size)} · ${shortTime(made.made_at)}` : '')}</span>
        {versions.length > 1 && !parts.editing && <ViewMenu said={`Version ${n}`} value={String(n)} onChange={(v) => parts.onVersion(Number(v))} options={[...versions].reverse().map((v) => ({ value: String(v.n), label: v.n === last ? `Version ${v.n}, the latest` : `Version ${v.n}` }))} />}
        {parts.views && <ViewMenu {...parts.views} />}
        {parts.menu.length > 0 && <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label={`More for ${a?.name ?? 'this'}`}><Icon icon={Ellipsis} size="sm" /></Button>} items={parts.menu} />}
        {parts.editing && <>
          <Button size="sm" variant="ghost" onClick={parts.onCancel}>Cancel</Button>
          <Button size="sm" variant="primary" disabled={!parts.save} onClick={() => parts.save?.()} title="Save as a new version (Ctrl+S, or ⌘S on a Mac). The one you edited stays.">Save as a new version</Button>
        </>}
      </header>
      {parts.notice}
      {parts.body}
    </section>
  )
}
