/* Files, for real: the folder of a session, as it is on disk, and each file in it to look at and, for text,
   to edit (brief 4.24).

   Only a session's own folder, and only inside it: the core checks every path. Text opens in an editor that
   highlights it quietly; Markdown is shown as it reads, as its source, or side by side, as it is typed; a
   page (HTML) in a frame that runs nothing; pictures, PDFs, videos and sound as themselves. A save is made
   only over the version that was opened: when the model or another program wrote the file meanwhile, the
   person is told and chooses. Beside the folder: the files models gave in the session (artifacts), with
   every version. */
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react'
import { ChevronDown, ChevronRight, Copy, File, FileCode, FilePlus, FileText, Film, Folder, FolderOpen, Gift, Image, Music, PenLine, Trash2 } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { useFilesFocus } from '@/data/artifacts'
import { useReal } from '@/data/real-sessions'
import { compareText, CoreProblem, deleteFile, draftKey, fileUrl, isUnder, listDeleted, listFolder, MOST_TEXT, newFile, putBack, readText, renameFile, saveText, useDrafts, useFolderTicks, watchFolders, type Deleted, type FolderEntry, type Listing, type Opened, type ShownAs } from '@/data/session-files'
import { Button, ContextMenu, Dialog, Glyph, Icon, Segmented, Select, Signal, Tip, type MenuEntry } from '@/ui'
import { toast } from '@/data/store'
import { Prose } from '@/ui/prose'
import { ArtifactList, ArtifactView, useArtifacts } from './artifact'
import { PdfPages } from './pdf'

/** The editor, loaded the first time a text file is opened. */
const Code = lazy(() => import('./code'))

/** A file's size, in the unit that suits it. */
function size(bytes: number): string {
  if (bytes < 1000) return `${bytes} bytes`
  if (bytes < 1_000_000) return `${(bytes / 1000).toFixed(1)} kB`
  if (bytes < 1_000_000_000) return `${(bytes / 1_000_000).toFixed(1)} MB`
  return `${(bytes / 1_000_000_000).toFixed(1)} GB`
}

const ICON: Record<ShownAs, LucideIcon> = { markdown: FileText, html: FileCode, text: FileText, image: Image, svg: Image, pdf: File, video: Film, audio: Music, other: File }

/** Text that reads as prose, whose long lines are wrapped. Code is not. */
const PROSE = /\.(txt|text|log)$/i

/** A name asked for in a dialog: for a new file, or a new name. `done` gives the core's words when it says no. */
export function NameIt({ title, text, initial, action, done, onClose }: { title: string; text: string; initial: string; action: string; done: (name: string) => Promise<string | null>; onClose: () => void }) {
  const [name, setName] = useState(initial)
  const [problem, setProblem] = useState<string | null>(null)
  const go = async () => {
    if (!name.trim()) return
    const said = await done(name.trim())
    if (said) setProblem(said)
    else onClose()
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name.trim()} onClick={() => void go()}>{action}</Button></>}>
      <form className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }} onSubmit={(e) => { e.preventDefault(); void go() }}>
        <label className="d-field"><span className="d-field__label">Where, in the folder</span><input className="d-input d-input--mono" autoFocus value={name} onChange={(e) => { setName(e.target.value); setProblem(null) }} /></label>
        {problem && <Signal level="caution">{problem}</Signal>}
      </form>
    </Dialog>
  )
}

/** Renames the open file, as the person asks; never over one that is there. */
function Rename({ session, entry, onRenamed }: { session: string; entry: FolderEntry; onRenamed: (e: FolderEntry) => void }) {
  const [open, setOpen] = useState(false)
  return (
    <>
      <Tip label="Rename"><Button size="sm" variant="ghost" iconOnly aria-label="Rename" onClick={() => setOpen(true)}><Icon icon={PenLine} size="sm" /></Button></Tip>
      {open && <NameIt title={`Rename ${entry.name}`} text="A new name, or a new place in the folder. A file that is there keeps its place." initial={entry.path} action="Rename"
        done={async (to) => { try { onRenamed(await renameFile(session, entry.path, to)); return null } catch (e) { return (e as Error).message } }} onClose={() => setOpen(false)} />}
    </>
  )
}

/** Asks before something too big to keep is deleted for good: it cannot be put back. */
function ForGood({ session, entry, why, onDone, onClose }: { session: string; entry: FolderEntry; why: string; onDone: () => void; onClose: () => void }) {
  const [problem, setProblem] = useState<string | null>(null)
  const go = async () => {
    try {
      await deleteFile(session, entry.path, true)
      toast(`${entry.name} deleted for good.`, undefined, 'task-done')
      onDone()
    } catch (e) {
      setProblem((e as Error).message)
    }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Delete ${entry.name} for good?`}
      text={`${why} Deleted for good, it cannot be put back, by Demido or from your system's trash.`}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="danger" onClick={() => void go()}>Delete for good</Button></>}>
      {problem && <Signal level="caution">{problem}</Signal>}
    </Dialog>
  )
}

/** Deletes the open file, as the person asks: it is kept in Demido for 30 days, to be put back. */
function Delete({ session, entry, onDeleted }: { session: string; entry: FolderEntry; onDeleted: () => void }) {
  const [open, setOpen] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [tooBig, setTooBig] = useState<string | null>(null)
  const go = async () => {
    try {
      await deleteFile(session, entry.path)
      setOpen(false)
      onDeleted()
    } catch (e) {
      if (e instanceof CoreProblem && e.status === 409) { setOpen(false); setTooBig(e.message) }
      else setProblem((e as Error).message)
    }
  }
  return (
    <>
      <Tip label="Delete"><Button size="sm" variant="ghost" iconOnly aria-label="Delete" onClick={() => { setProblem(null); setOpen(true) }}><Icon icon={Trash2} size="sm" /></Button></Tip>
      {open && (
        <Dialog open onOpenChange={(o) => !o && setOpen(false)} title={`Delete ${entry.name}?`}
          text="It is taken out of the session's folder and kept in Demido for 30 days: Files can put it back where it was. An edit of it not saved is let go."
          actions={<><Button onClick={() => setOpen(false)}>Cancel</Button><Button variant="danger" onClick={() => void go()}>Delete</Button></>}>
          {problem && <Signal level="caution">{problem}</Signal>}
        </Dialog>
      )}
      {tooBig && <ForGood session={session} entry={entry} why={tooBig} onDone={() => { setTooBig(null); onDeleted() }} onClose={() => setTooBig(null)} />}
    </>
  )
}

/** The files and folders deleted from the folder that are still kept, each to be put back. Read again when the
    folder changes. A file put back is opened; a folder is shown in the tree. */
export function DeletedFiles({ session, onBack }: { session: string; onBack: (e: FolderEntry) => void }) {
  const tick = useFolderTicks((s) => s.ticks[session] ?? 0)
  const [kept, setKept] = useState<Deleted[]>([])
  const [problem, setProblem] = useState<string | null>(null)
  useEffect(() => {
    let alive = true
    listDeleted(session).then((k) => { if (alive) setKept(k) }, () => {})
    return () => { alive = false }
  }, [session, tick])
  if (!kept.length) return null
  const back = async (d: Deleted) => {
    try {
      const back = await putBack(session, d.id)
      if (back.kind === 'file') onBack(back)
      setProblem(null)
    } catch (e) {
      setProblem((e as Error).message)
    }
  }
  return (
    <>
      <p className="d-list__label">Deleted, kept for 30 days</p>
      <ul className="d-list">
        {kept.map((d) => (
          <li key={d.id} className="d-row d-row--compact files__deleted">
            <span className="d-row__lead"><Icon icon={d.kind === 'folder' ? Folder : File} size="sm" /></span>
            <span className="d-row__text"><span className="d-row__title d-text-secondary">{d.path}</span></span>
            <Button size="sm" variant="ghost" onClick={() => void back(d)}>Put back</Button>
          </li>
        ))}
      </ul>
      {problem && <Signal level="caution">{problem}</Signal>}
    </>
  )
}

/** One folder of the tree: listed when it is first opened. */
/** What a right click on a file or a folder in the tree offers. */
function useEntryMenu(session: string, onOpen: (e: FolderEntry) => void, onRenamed?: (from: string, to: FolderEntry) => void, onDeleted?: (path: string) => void) {
  const [naming, setNaming] = useState<{ kind: 'rename' | 'new'; entry: FolderEntry } | null>(null)
  const [tooBig, setTooBig] = useState<{ entry: FolderEntry; why: string } | null>(null)
  const bump = useFolderTicks((s) => s.bump)
  const copyPath = (p: string) => void navigator.clipboard.writeText(p).then(() => toast('Copied.'), () => toast('Not copied.', undefined, 'task-failed'))
  const remove = async (e: FolderEntry) => {
    try {
      const gone = await deleteFile(session, e.path)
      bump(session)
      onDeleted?.(e.path)
      toast(`${e.name} deleted.`, { label: 'Put back', run: () => void putBack(session, gone.id).then(() => bump(session)) }, 'task-done')
    } catch (err) {
      if (err instanceof CoreProblem && err.status === 409) setTooBig({ entry: e, why: err.message })
      else toast(`Not deleted. ${(err as Error).message}`, undefined, 'task-failed')
    }
  }
  const items = (e: FolderEntry, toggle: () => void, out: boolean): MenuEntry[] => e.kind === 'folder'
    ? [
        { label: out ? 'Fold' : 'Unfold', lead: <Icon icon={out ? Folder : FolderOpen} size="sm" />, onSelect: toggle },
        { label: 'New file here…', lead: <Icon icon={FilePlus} size="sm" />, onSelect: () => setNaming({ kind: 'new', entry: e }) },
        { label: 'Rename…', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setNaming({ kind: 'rename', entry: e }) },
        { label: 'Copy the path', lead: <Icon icon={Copy} size="sm" />, onSelect: () => copyPath(e.path) },
        { kind: 'sep' },
        { label: 'Delete', hint: 'can be put back', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void remove(e) },
      ]
    : [
        { label: 'Open', lead: <Icon icon={File} size="sm" />, onSelect: () => onOpen(e) },
        { label: 'Rename…', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setNaming({ kind: 'rename', entry: e }) },
        { label: 'Copy the path', lead: <Icon icon={Copy} size="sm" />, onSelect: () => copyPath(e.path) },
        { kind: 'sep' },
        { label: 'Delete', hint: 'can be put back', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void remove(e) },
      ]
  const dialog = naming && (naming.kind === 'rename'
    ? <NameIt title="Rename" text="In the session's folder." initial={naming.entry.path} action="Rename" onClose={() => setNaming(null)}
        done={async (to) => { try { const moved = await renameFile(session, naming.entry.path, to); bump(session); onRenamed?.(naming.entry.path, moved); return null } catch (err) { return err instanceof CoreProblem && err.status === 409 ? `${to} is there already.` : (err as Error).message } }} />
    : <NameIt title="New file" text={`In ${naming.entry.path}.`} initial={`${naming.entry.path}/notes.md`} action="Make it" onClose={() => setNaming(null)}
        done={async (p) => { try { const made = await newFile(session, p); bump(session); onOpen(made); return null } catch (err) { return err instanceof CoreProblem && err.status === 409 ? `${p} is there already.` : (err as Error).message } }} />)
  const forGood = tooBig && <ForGood session={session} entry={tooBig.entry} why={tooBig.why} onClose={() => setTooBig(null)}
    onDone={() => { const path = tooBig.entry.path; setTooBig(null); bump(session); onDeleted?.(path) }} />
  return { items, dialog: <>{dialog}{forGood}</> }
}

export function Branch({ session, path, depth, open, onOpen, filter = '', onRenamed, onDeleted }: { session: string; path: string; depth: number; open: string | null; onOpen: (e: FolderEntry) => void; filter?: string; onRenamed?: (from: string, to: FolderEntry) => void; onDeleted?: (path: string) => void }) {
  const menu = useEntryMenu(session, onOpen, onRenamed, onDeleted)
  const [listing, setListing] = useState<Listing | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [unfolded, setUnfolded] = useState<Record<string, boolean>>({})
  const drafts = useDrafts((s) => s.drafts)
  // Listed again when the folder may have changed; what was listed stays until then.
  const tick = useFolderTicks((s) => s.ticks[session] ?? 0)
  useEffect(() => {
    let alive = true
    listFolder(session, path).then((l) => { if (alive) { setListing(l); setError(null) } }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [session, path, tick])
  if (error) return <p className="app-empty" style={{ paddingInlineStart: `${depth}rem` }}>{error}</p>
  if (!listing) return <p className="app-empty" style={{ paddingInlineStart: `${depth}rem` }}><Glyph name="task-running" busy /> Reading…</p>
  if (!listing.entries.length && depth === 0) return <p className="app-empty">The folder is empty.</p>
  return (
    <ul className="d-list">
      {listing.entries.filter((e) => !filter || e.kind === 'folder' || e.name.toLowerCase().includes(filter.toLowerCase())).map((e) => {
        const folder = e.kind === 'folder'
        const out = unfolded[e.path]
        const unsaved = !folder && Boolean(drafts[draftKey(session, e.path)])
        return (
          <li key={e.path}>
            <ContextMenu items={menu.items(e, () => setUnfolded({ ...unfolded, [e.path]: !out }), Boolean(out))}>
            <button type="button" className="d-row d-row--compact" style={{ paddingInlineStart: `calc(var(--d-space-8) + ${depth}rem)` }} aria-current={e.path === open ? 'true' : undefined} aria-expanded={folder ? Boolean(out) : undefined}
              onClick={() => (folder ? setUnfolded({ ...unfolded, [e.path]: !out }) : onOpen(e))}>
              <span className="d-row__lead"><Icon icon={folder ? (out ? ChevronDown : ChevronRight) : ICON[e.shown_as ?? 'other']} /></span>
              <span className="d-row__text"><span className="d-row__title">{e.name}</span></span>
              {unsaved && <span className="d-row__meta files__unsaved">Not saved</span>}
              {!folder && !unsaved && <span className="d-row__meta">{size(e.size)}</span>}
            </button>
            </ContextMenu>
            {folder && out && <Branch session={session} path={e.path} depth={depth + 1} open={open} onOpen={onOpen} filter={filter} onRenamed={onRenamed} onDeleted={onDeleted} />}
          </li>
        )
      })}
      {listing.more > 0 && <li className="app-empty">{listing.more.toLocaleString()} more not listed.</li>}
      {menu.dialog}
    </ul>
  )
}

/** What is different between the file as it is now and the person's edit, fetched when it is opened. */
function Different({ session, path, text }: { session: string; path: string; text: string }) {
  const [shown, setShown] = useState<{ diff: string; stat: string } | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  const load = () => { compareText(session, path, text).then(setShown, (e: Error) => setFailed(e.message)) }
  const kind = (line: string) =>
    line.startsWith('+++') || line.startsWith('---') ? 'file' : line.startsWith('+') ? 'add' : line.startsWith('-') ? 'del' : line.startsWith('@@') ? 'hunk' : undefined
  return (
    <details className="d-disclosure chat__diff" onToggle={(e) => { if (e.currentTarget.open) load() }}>
      <summary>What is different {shown && <span className="d-text-tertiary">{shown.stat}</span>}</summary>
      <div className="d-disclosure__body">
        <p className="d-type-caption d-text-tertiary">Lines with − are in the file now; lines with + are only in your edit.</p>
        {failed ? <p className="d-type-caption d-text-secondary">{failed}</p>
          : shown === null ? <p className="d-type-caption d-text-tertiary">Comparing…</p>
          : <pre className="d-code chat__diff-text"><code>{shown.diff.replace(/\n$/, '').split('\n').map((line, i) => <span key={i} data-line={kind(line)}>{line}{'\n'}</span>)}</code></pre>}
      </div>
    </details>
  )
}

/** A text file, in the editor: saved over the version it was opened at. */
function TextFile({ session, entry, onRenamed, onDeleted, bare }: { session: string; entry: FolderEntry; onRenamed: (e: FolderEntry) => void; onDeleted: () => void; bare?: boolean }) {
  const kind = entry.shown_as ?? 'text'
  const key = draftKey(session, entry.path)
  const draft = useDrafts((s) => s.drafts[key])
  const put = useDrafts((s) => s.put)
  const tick = useFolderTicks((s) => s.ticks[session] ?? 0)
  // The file as it was last read from disk.
  const [opened, setOpened] = useState<Opened | null>(null)
  const seen = useRef<Opened | null>(null)
  const take = (o: Opened | null) => { seen.current = o; setOpened(o) }
  // What the editor was started with: a new `n` starts it again.
  const [start, setStart] = useState({ text: '', n: 0 })
  const [error, setError] = useState<string | null>(null)
  // A new round opens the file again.
  const [round, setRound] = useState(0)
  const [saving, setSaving] = useState(false)
  const savingNow = useRef(false)
  // Tells what was typed in the editor and not yet told: a save takes all of it.
  const flush = useRef<(() => void) | null>(null)
  const [refused, setRefused] = useState<{ message: string; changed: boolean } | null>(null)
  const [view, setView] = useState<'preview' | 'split' | 'source'>(draft ? 'split' : 'preview')

  useEffect(() => {
    let alive = true
    take(null)
    setError(null)
    readText(session, entry.path, entry.size).then((o) => {
      if (!alive) return
      take(o)
      setStart((s) => ({ text: useDrafts.getState().drafts[key]?.text ?? o.text, n: s.n + 1 }))
    }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [session, entry.path, entry.size, key, round])

  // The model, a program or a save may have changed the folder: read the file again. An edit not saved
  // stays in the editor (and is told when the file changed under it); with none, the editor shows the file
  // as it is now.
  useEffect(() => {
    if (!tick) return
    let alive = true
    readText(session, entry.path, entry.size).then((o) => {
      const was = seen.current
      if (!alive || savingNow.current || !was || (was.version === o.version && was.text === o.text)) return
      take(o)
      if (!useDrafts.getState().drafts[key]) setStart((s) => ({ text: o.text, n: s.n + 1 }))
    }, () => {})
    return () => { alive = false }
  }, [tick, session, entry.path, entry.size, key])

  const partial = entry.size > MOST_TEXT
  const editable = Boolean(opened?.version) && !partial
  // Written since it was edited here, before the edit was saved.
  const stale = Boolean(draft && opened?.version && draft.version !== opened.version)
  const shown = draft?.text ?? opened?.text ?? ''
  const previewable = kind === 'markdown' || kind === 'html'
  const panes = previewable ? view : 'source'
  const bytes = useMemo(() => (opened && !partial ? new TextEncoder().encode(opened.text).length : entry.size), [opened, partial, entry.size])
  const modified = opened?.modified ?? entry.modified

  const changed = (text: string) => {
    const now = seen.current
    if (!now?.version || partial) return
    const base = useDrafts.getState().drafts[key]?.version ?? now.version
    put(key, text === now.text && base === now.version ? null : { text, version: base })
  }
  const save = async (replaces?: string) => {
    flush.current?.()
    const d = useDrafts.getState().drafts[key]
    if (!d || savingNow.current) return
    savingNow.current = true
    setSaving(true)
    setRefused(null)
    try {
      const saved = await saveText(session, entry.path, d.text, replaces ?? d.version)
      take({ text: d.text, version: saved.version, modified: saved.modified })
      // What was typed while it was saving stays an edit, made to the version just saved.
      const now = useDrafts.getState().drafts[key]
      put(key, now && now.text !== d.text ? { text: now.text, version: saved.version } : null)
    } catch (e) {
      setRefused({ message: (e as Error).message, changed: e instanceof CoreProblem && e.code === 'changed' })
    } finally {
      savingNow.current = false
      setSaving(false)
    }
  }
  const dropMine = () => {
    put(key, null)
    setRefused(null)
    setRound((r) => r + 1)
  }

  const preview = useMemo(() => {
    if (opened === null) return null
    // A page in a frame that runs nothing and reaches nothing: no scripts, no forms, no address of its own.
    return kind === 'markdown' ? <Prose text={shown} /> : <iframe className="files__frame" title={`${entry.name}, as a page`} sandbox="" srcDoc={shown} />
  }, [kind, shown, opened, entry.name])

  const conflict = Boolean(refused?.changed || stale)
  return (
    <section className="chat" style={{ gridTemplateRows: refused || stale ? 'auto auto minmax(0, 1fr)' : 'auto minmax(0, 1fr)' }} aria-label="File">
      <header className="chat__head chat__head--tools">
        {!bare && <span className="chat__title">{entry.name}</span>}
        <span className="d-type-caption d-text-tertiary">
          {size(bytes)}{modified ? ` · ${new Date(modified).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' })}` : ''}
          {partial ? ` · the first ${size(MOST_TEXT)} are shown, so it is not edited here` : ''}
        </span>
        <span className="app-spacer" />
        {previewable && <Segmented small label="View" value={view} onChange={setView} options={[{ value: 'preview', label: kind === 'html' ? 'As a page' : 'As it reads' }, { value: 'split', label: 'Side by side' }, { value: 'source', label: 'Source' }]} />}
        <Rename session={session} entry={entry} onRenamed={onRenamed} />
        <Delete session={session} entry={entry} onDeleted={onDeleted} />
        {editable && (
          <>
            <span className="d-type-caption d-text-secondary" aria-live="polite">{saving ? 'Saving…' : draft ? 'Not saved' : ''}</span>
            <Button size="sm" variant="primary" disabled={!draft || saving} onClick={() => void save()} title="Save (Ctrl+S, or ⌘S on a Mac)">Save</Button>
          </>
        )}
      </header>
      {(refused || stale) && (
        <div className="files__notice">
          {conflict ? (
            <Signal level="caution" actions={<>
              <Button size="sm" onClick={() => void save('*')} disabled={saving}>Save mine over it</Button>
              <Button size="sm" variant="ghost" onClick={dropMine}>Drop mine and open it again</Button>
            </>}>
              {entry.name} was written by the model or another program after you began editing it here, so your edit is not saved.
              {draft && <Different key={`${draft.version}:${opened?.version}`} session={session} path={entry.path} text={draft.text} />}
            </Signal>
          ) : <Signal level="error">The file was not saved: {refused?.message}</Signal>}
        </div>
      )}
      {error ? <div className="files__preview"><Signal level="caution">{error}</Signal></div>
        : opened === null ? <p className="app-empty"><Glyph name="task-running" busy /> Reading…</p>
        : (
          <div className="files__panes" data-view={panes === 'source' ? 'edit' : panes === 'preview' ? 'preview' : 'split'}>
            <Suspense fallback={<p className="app-empty files__edit"><Glyph name="task-running" busy /> Opening the editor…</p>}>
              <Code key={start.n} name={entry.name} text={start.text} readOnly={!editable} wrap={kind === 'markdown' || PROSE.test(entry.name)} onChange={changed} onSave={() => void save()} flush={flush} />
            </Suspense>
            {previewable && <div className="files__preview">{preview}</div>}
          </div>
        )}
    </section>
  )
}

/** A file, shown as what it is. */
export function Viewer({ session, entry, folder, onRenamed, onDeleted, bare }: { session: string; entry: FolderEntry; folder: string; onRenamed: (e: FolderEntry) => void; onDeleted: () => void; bare?: boolean }) {
  const kind = entry.shown_as ?? 'other'
  if (kind === 'markdown' || kind === 'html' || kind === 'text') return <TextFile session={session} entry={entry} onRenamed={onRenamed} onDeleted={onDeleted} bare={bare} />
  const url = fileUrl(session, entry.path)
  return (
    <section className="chat" style={{ gridTemplateRows: 'auto minmax(0, 1fr)' }} aria-label="File">
      <header className="chat__head chat__head--tools">
        {!bare && <span className="chat__title">{entry.name}</span>}
        <span className="d-type-caption d-text-tertiary">{size(entry.size)}{entry.modified ? ` · changed ${new Date(entry.modified).toLocaleString()}` : ''}</span>
        <span className="app-spacer" />
        <Rename session={session} entry={entry} onRenamed={onRenamed} />
        <Delete session={session} entry={entry} onDeleted={onDeleted} />
      </header>
      {kind === 'image' || kind === 'svg' ? <div className="files__preview files__media"><img src={url} alt={entry.name} /></div>
        : kind === 'pdf' ? <PdfPages url={url} name={entry.name} />
        : kind === 'video' ? <div className="files__preview files__media"><video controls src={url} /></div>
        : kind === 'audio' ? <div className="files__preview files__media"><audio controls src={url} /></div>
        : <p className="app-empty">Demido does not show this kind of file. It is at <span className="d-mono">{folder}/{entry.path}</span>.</p>}
    </section>
  )
}

type Open = { kind: 'file'; entry: FolderEntry } | { kind: 'artifact'; id: string; n?: number }

export function RealFiles() {
  const list = useReal((s) => s.list)
  const focus = useFilesFocus((s) => s.focus)
  const clearFocus = useFilesFocus((s) => s.clear)
  // The session chosen and what is open in it, changed together: another session opens nothing yet.
  const [state, setState] = useState<{ session: string | null; open: Open | null }>({ session: null, open: null })
  const shown = (list ?? []).filter((s) => s.folder || (s.artifacts ?? 0) > 0 || s.id === state.session)
  const session = shown.find((s) => s.id === state.session) ?? shown[0]
  const artifacts = useArtifacts(session?.id)
  const open = session && (state.session === null || state.session === session.id) ? state.open : null
  useEffect(() => { watchFolders() }, [])
  // An artifact opened from the conversation.
  useEffect(() => {
    if (!focus) return
    setState({ session: focus.session, open: { kind: 'artifact', id: focus.artifact, n: focus.n } })
    clearFocus()
  }, [focus, clearFocus])
  const openFile = (entry: FolderEntry) => setState({ session: session?.id ?? null, open: { kind: 'file', entry } })
  const [making, setMaking] = useState(false)
  return (
    <div className="app-split">
      <aside className="app-side" aria-label="Files">
        <div className="app-side__head"><span className="d-type-headline">Files</span></div>
        {!list ? <p className="app-empty"><Glyph name="task-running" busy /> Reading the sessions…</p>
          : !session ? <p className="app-empty">No session has a folder, or a file a model gave, yet. Give a session a folder in its header, and its files appear here.</p>
          : <>
            <Select label="Session" value={session.id} onChange={(id) => setState({ session: id, open: null })} options={shown.map((s) => ({ value: s.id, label: s.title }))} />
            <div className="app-side__scroll">
              {artifacts && artifacts.length > 0 && <>
                <p className="d-list__label"><Icon icon={Gift} size="sm" /> Given to you</p>
                <ArtifactList artifacts={artifacts} open={open?.kind === 'artifact' ? open.id : null} onOpen={(x) => setState({ session: session.id, open: { kind: 'artifact', id: x.id } })} />
              </>}
              {session.folder && <>
                <p className="d-list__label files__folder-label">
                  <span><Icon icon={Folder} size="sm" /> {session.folder.split(/[\\/]/).filter(Boolean).at(-1)}</span>
                  <Button size="sm" variant="ghost" onClick={() => setMaking(true)}>New file</Button>
                </p>
                <Branch key={session.id} session={session.id} path="" depth={0} open={open?.kind === 'file' ? open.entry.path : null} onOpen={openFile}
                  onDeleted={(p) => { if (open?.kind === 'file' && isUnder(open.entry.path, p)) setState({ session: session.id, open: null }) }}
                  onRenamed={(from, to) => { if (open?.kind === 'file' && isUnder(open.entry.path, from)) openFile({ ...open.entry, path: to.path + open.entry.path.slice(from.length) }) }} />
                <DeletedFiles session={session.id} onBack={openFile} />
              </>}
            </div>
            {session.folder && <p className="app-side__foot">{session.folder}</p>}
          </>}
      </aside>
      {making && session && <NameIt title="A new file" text="An empty file in the session's folder, to write in here. A file that is there is left as it is." initial="notes.md" action="Make it"
        done={async (path) => { try { openFile(await newFile(session.id, path)); return null } catch (e) { return e instanceof CoreProblem && e.status === 409 ? `There is a file ${path} in the folder already.` : (e as Error).message } }} onClose={() => setMaking(false)} />}
      {session && open?.kind === 'file' ? <Viewer key={`${session.id}\u0000${open.entry.path}`} session={session.id} entry={open.entry} folder={session.folder ?? ''} onRenamed={openFile} onDeleted={() => setState({ session: session.id, open: null })} />
        : session && open?.kind === 'artifact' ? <ArtifactView key={`${open.id}:${open.n ?? 'last'}`} session={session.id} id={open.id} n={open.n} folder={session.folder ?? null} onPut={openFile} />
        : <section className="chat" aria-label="File"><div className="files__preview app-stack">
          <p className="app-empty">{session ? 'Pick a file on the left.' : 'The files of a session with a folder, and the files models gave you, are shown here.'}</p>
        </div></section>}
    </div>
  )
}
