/* A file, shown as what it is. Text opens in an editor that highlights it quietly; Markdown is shown as it reads, as its
   source, or side by side, as it is typed; a page (HTML) in a frame that runs nothing; rows and columns as a table;
   pictures, PDFs, videos and sound as themselves; an archive as the files in it. A save is made only over the version that was opened: when the model or
   another program wrote the file meanwhile, the person is told and chooses.

   What stands around it is not its own: it gives its parts (`Parts`) to `frame`. Files puts them into the head of its page,
   a session's folder into a small bar. */
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type MouseEvent, type ReactNode } from 'react'
import { ChevronDown, ClipboardCopy, Download, Ellipsis, FileQuestionMark, PenLine, SquareArrowOutUpRight, Trash2, WrapText } from 'lucide-react'
import { CoreProblem } from '@/data/core'
import { useHolds } from '@/data/holds'
import { aboutFile, smallPicture } from '@/data/files'
import { resolveLink, usePlaces } from '@/data/places'
import { compareText, draftKey, fileUrl, isPlace, MOST_TEXT, readText, sameText, saveText, useDrafts, useFolderTick, whyRead, type FolderEntry, type Opened } from '@/data/session-files'
import { toast } from '@/data/toasts'
import { Button, Empty, Glyph, Icon, Menu, Signal, type MenuEntry } from '@/ui'
import { Chart } from '@/ui/chart'
import { copyText } from '@/ui/clipboard'
import { count, length, longTime, plural, shortSize, shortTime } from '@/ui/format'
import { ArchiveView } from './archive'
import { NameIt } from './ask'
import { ARCHIVE, CANVAS, CHART, entryAt, joined, kindOf, PROSE, seen as shownName, TABLE, TIFF, told } from './kinds'
import { besideNote, targetOf, useLinked } from './linked'
import { download, make, outside, remove, rename, taken, thingOf } from './ops'
import { PdfPages } from './pdf'
import { PictureView } from './picture'
import { Questions } from './questions'
import { Reading } from './reading'
import { TableView } from './table'

/** The editor, loaded the first time a text file is opened. */
const Code = lazy(() => import('./code'))
const Canvas = lazy(() => import('@/features/vault/canvas'))

/** Where in a file to be: at a line, with what was looked for in it; or at a heading. `at` tells one asking from the next. */
export interface Spot { line?: number; hit?: string; anchor?: string; at: number }

export type View = 'preview' | 'split' | 'source'
export interface Parts {
  /** What is to be known of its writing: "Not saved", "Saving…", or nothing. */
  state: string
  views: { value: View; options: { value: View; label: string }[]; onChange: (v: View) => void } | null
  /** Saves it, when there is something to save. */
  save: (() => void) | null
  saving: boolean
  /** Its text can be changed here. */
  editable: boolean
  menu: MenuEntry[]
  size: number
  modified: number | null
  /** More about it, known only once it is open: its lines, its width. */
  facts: [name: string, value: string][]
  /** Something the person must decide, over what is shown. */
  notice: ReactNode
  body: ReactNode
}
export interface ViewerProps {
  session: string
  entry: FolderEntry
  folder: string
  onRenamed: (e: FolderEntry) => void
  onDeleted: () => void
  /** Another file, by a link in this one. */
  onOpen?: (e: FolderEntry, spot?: Spot) => void
  spot?: Spot
  /** The file before or after it, for pictures. */
  onStep?: (way: 1 | -1) => void
  bare?: boolean
  frame?: (parts: Parts) => ReactNode
}

/** What is different between the file as it is now and the person's edit, fetched when it is opened. */
function Different({ session, path, text }: { session: string; path: string; text: string }) {
  const [shown, setShown] = useState<{ diff: string; stat: string } | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  const load = () => { compareText(session, path, text).then(setShown, (e: Error) => setFailed(e.message)) }
  const kind = (line: string) =>
    line.startsWith('+++') || line.startsWith('---') ? 'file' : line.startsWith('+') ? 'add' : line.startsWith('-') ? 'del' : line.startsWith('@@') ? 'hunk' : undefined
  return (
    <details className="d-disclosure" onToggle={(e) => { if (e.currentTarget.open) load() }}>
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

/** The heading of a drawn text that has these words. */
function toHeading(box: Element | null, words: string) {
  const plain = (t: string | null) => (t ?? '').trim().toLocaleLowerCase(), want = plain(words.replace(/^\^/, ''))
  const all = [...(box?.querySelectorAll('h1, h2, h3, h4, h5, h6') ?? [])]
  // `#a-heading`, as web pages and GitHub name one, is the same as its words.
  const dashed = (t: string) => t.replace(/[^\p{L}\p{N}\s-]/gu, '').replace(/\s+/g, '-')
  ;(all.find((h) => plain(h.textContent) === want) ?? all.find((h) => dashed(plain(h.textContent)) === dashed(want)))?.scrollIntoView({ block: 'start' })
}

/** A text file, in the editor: saved over the version it was opened at. */
function TextFile({ session, entry, onOpen, spot, frame }: { session: string; entry: FolderEntry; onOpen?: ViewerProps['onOpen']; spot?: Spot; frame: (parts: Parts) => ReactNode }) {
  const kind = entry.shown_as ?? 'text'
  const key = draftKey(session, entry.path)
  const draft = useDrafts((s) => s.drafts[key])
  const put = useDrafts((s) => s.put)
  const tick = useFolderTick(session)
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
  useHolds(() => { flush.current?.(); return useDrafts.getState().drafts[key] ? 'typed' : null })
  const asks = useRef<{ find: () => void; line: () => void } | null>(null)
  const [refused, setRefused] = useState<{ message: string; changed: boolean } | null>(null)
  const [view, setView] = useState<View>(spot?.line ? 'source' : draft ? 'split' : entry.size === 0 && entry.modified !== null ? 'source' : 'preview')
  const [wrap, setWrap] = useState(kind === 'markdown' || PROSE.test(entry.name))
  const [at, setAt] = useState<[line: number, column: number, chosen: number] | null>(null)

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
      if (!alive || savingNow.current || !was || (was.version === o.version && (o.version !== null || was.text === o.text))) return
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
  const chart = CHART.test(entry.name), table = TABLE.test(entry.name)
  const previewable = kind === 'markdown' || kind === 'html' || chart || table
  const panes: View = previewable ? view : 'source'
  const bytes = useMemo(() => (opened && !partial ? new TextEncoder().encode(opened.text).length : entry.size), [opened, partial, entry.size])
  const has = useMemo(() => ({ lines: shown ? shown.split('\n').length - (shown.endsWith('\n') ? 1 : 0) : 0, words: shown.match(/[\p{L}\p{N}][\p{L}\p{N}'’-]*/gu)?.length ?? 0 }), [shown])

  const changed = (text: string) => {
    const now = seen.current
    if (!now?.version || partial) return
    const base = useDrafts.getState().drafts[key]?.version ?? now.version
    put(key, sameText(text, now.text) && base === now.version ? null : { text, version: base })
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
  const linked = useLinked(session, entry.path, kind === 'markdown')
  const reading = useMemo(() => ({ where: session, find: linked.known }), [session, linked.known])
  const goTo = useMemo(() => (spot?.line ? { line: spot.line, hit: spot.hit } : null), [spot])
  const readingBox = useRef<HTMLDivElement>(null)
  const is = opened !== null
  useEffect(() => { if (spot?.line) setView((v) => (v === 'preview' ? 'source' : v)) }, [spot])
  useEffect(() => { if (is && spot?.anchor) { const t = window.setTimeout(() => toHeading(readingBox.current, spot.anchor!), 60); return () => window.clearTimeout(t) } }, [is, spot])

  const dropMine = () => {
    put(key, null)
    setRefused(null)
    setRound((r) => r + 1)
  }

  const preview = useMemo(() => {
    if (opened === null) return null
    if (table) return <TableView text={shown} name={entry.name} />
    // A page in a frame that runs nothing and reaches nothing: no scripts, no forms, no address of its own.
    return chart ? <Chart source={shown} /> : kind === 'markdown' ? <Reading text={shown} from={reading} /> : <iframe className="files__frame" title={`${entry.name}, as a page`} sandbox="" srcDoc={shown} />
  }, [kind, chart, table, shown, opened, entry.name, reading])
  // A link to a file of this place opens it here, one to another note wherever that is; any other goes where it leads, outside.
  const follow = (e: MouseEvent) => {
    const to = targetOf((e.target as Element).closest('a[href]')?.getAttribute('href'))
    if (!to) return
    e.preventDefault()
    if (!to.target) { toHeading(readingBox.current, to.anchor); return }
    if (!onOpen) return
    void linked.look(to.target).then((path) => {
      if (path === entry.path && to.anchor) { toHeading(readingBox.current, to.anchor); return }
      if (path) { onOpen(entryAt(path), to.anchor ? { anchor: to.anchor, at: Date.now() } : undefined); return }
      const wiki = to.wiki && !/\.\w{2,5}$/.test(to.target)
      const makeIt = async () => {
        try {
          const path = linked.vault && isPlace(session) ? (await resolveLink(session.slice(6), to.target, entry.path)).would_be : besideNote(entry.path, to.target)
          onOpen(await make(session, path, 'file'))
        } catch (err) { toast(`The note was not made. ${(err as Error).message}`, undefined, 'task-failed') }
      }
      toast(`There is no ${wiki ? 'note' : 'file'} ${told(to.target)} yet.`, wiki ? { label: 'Make it', run: () => void makeIt() } : undefined)
    }, (err: Error) => toast(`The link could not be followed. ${err.message}`, undefined, 'task-failed'))
  }

  const conflict = Boolean(refused?.changed || stale)
  const notice = refused || stale ? (
    <div className="files__notice">
      {conflict ? (
        <Signal level="caution" actions={<>
          <Button size="sm" onClick={() => void save('*')} disabled={saving}>Save mine over it</Button>
          <Button size="sm" variant="ghost" onClick={dropMine}>Drop mine and open it again</Button>
        </>}>
          {shownName(entry.name)} was written by the model or another program after you began editing it here, so your edit is not saved.
          {draft && <Different key={`${draft.version}:${opened?.version}`} session={session} path={entry.path} text={draft.text} />}
        </Signal>
      ) : <Signal level="error">The file was not saved: {refused?.message}</Signal>}
    </div>
  ) : partial ? <div className="files__notice"><Signal level="note">Its first {shortSize(MOST_TEXT)} are shown. A file this long is not edited here.</Signal></div>
    : opened && !editable ? <div className="files__notice"><Signal level="note">{whyRead(shownName(entry.name), opened)}</Signal></div> : null

  return frame({
    state: saving ? 'Saving…' : draft ? 'Not saved' : '',
    views: previewable ? { value: view, onChange: setView, options: [{ value: 'preview', label: kind === 'html' ? 'As a page' : chart ? 'Drawn' : table ? 'As a table' : 'As it reads' }, { value: 'split', label: 'Side by side' }, { value: 'source', label: 'Source' }] } : null,
    save: editable && draft && !saving ? () => void save() : null,
    saving,
    editable,
    menu: panes === 'preview' ? [] : [
      { label: 'Find in its text', hint: 'Ctrl+F', onSelect: () => window.setTimeout(() => asks.current?.find()) },
      { label: 'Go to a line…', hint: 'Ctrl+Alt+G', onSelect: () => window.setTimeout(() => asks.current?.line()) },
      { label: 'Wrap long lines', lead: <Icon icon={WrapText} size="sm" />, checked: wrap, onSelect: () => setWrap(!wrap) },
    ],
    size: bytes,
    modified: opened?.modified ?? entry.modified,
    facts: opened === null ? [] : [
      ...(table ? [] : [[partial ? 'Lines shown' : 'Lines', count(has.lines)], ...(kind === 'markdown' || PROSE.test(entry.name) ? [[partial ? 'Words shown' : 'Words', count(has.words)]] : [])] as [string, string][]),
      ...(at && panes !== 'preview' ? [at[2] ? ['Chosen', plural(at[2], 'letter')] : ['Writing at', `Line ${at[0]}, column ${at[1]}`]] as [string, string][] : []),
    ],
    notice,
    body: error ? <div className="files__preview"><Signal level="caution" actions={<Button size="sm" onClick={() => setRound((r) => r + 1)}>Try again</Button>}>{shownName(entry.name)} could not be read. {error}</Signal></div>
      : opened === null ? <p className="app-empty files__reading"><Glyph name="task-running" busy /> Reading…</p>
      : (
        <div className="files__panes" data-view={panes === 'source' ? 'edit' : panes === 'preview' ? 'preview' : 'split'}>
          <Suspense fallback={<p className="app-empty files__edit"><Glyph name="task-running" busy /> Opening the editor…</p>}>
            <Code key={start.n} name={entry.name} text={start.text} readOnly={!editable} wrap={wrap} onChange={changed} onSave={() => void save()} flush={flush} onAt={(l, c, n) => setAt([l, c, n])} asks={asks} goTo={goTo} />
          </Suspense>
          {previewable && (table || kind === 'html' ? <div className="files__preview files__preview--whole">{preview}</div> : <div ref={readingBox} className="files__preview" tabIndex={0} aria-label={`${shownName(entry.name)}, as it reads`} onClick={follow}><div className="files__reading-width">{preview}</div></div>)}
        </div>
      ),
  })
}

/** Any other file: seen, not changed. */
/** More points than this, and no browser draws a picture whole. */
const MOST_POINTS = 220_000_000
/** Why a picture is not drawn. The core reads its measures without opening it, so one that is only too large is not called damaged. */
function NotDrawn({ where, entry }: { where: string; entry: FolderEntry }) {
  const [is, setIs] = useState<{ w: number; h: number } | null>(null)
  useEffect(() => {
    let alive = true
    aboutFile(where, entry.path).then((a) => { if (alive && a.width && a.height) setIs({ w: a.width, h: a.height }) }, () => {})
    return () => { alive = false }
  }, [where, entry.path])
  return <Signal level="caution">{told(entry.name)} could not be shown: {is && is.w * is.h > MOST_POINTS ? `at ${is.w} × ${is.h} points it is too large to be drawn here.` : 'it is damaged, or not the kind of picture its name says.'}</Signal>
}

function ShownFile({ session, entry, folder, onOpen, onStep, frame }: { session: string; entry: FolderEntry; folder: string; onOpen?: ViewerProps['onOpen']; onStep?: (way: 1 | -1) => void; frame: (parts: Parts) => ReactNode }) {
  const kind = entry.shown_as ?? 'other'
  const [facts, setFacts] = useState<[string, string][]>([])
  const [bad, setBad] = useState(false)
  // Read again when the file is written: the address stays the same, so it is told apart by when it changed.
  // A picture no browser draws is drawn from the one the core makes of it.
  const url = TIFF.test(entry.name) ? smallPicture(session, entry, 1280) : `${fileUrl(session, entry.path)}${entry.modified ? `&at=${entry.modified}` : ''}`
  const here = usePlaces((s) => s.here)
  const heard = (e: { currentTarget: HTMLMediaElement }) => { const m = e.currentTarget, v = m as HTMLVideoElement; setFacts([...(length(m.duration) ? [['Length', length(m.duration)] as [string, string]] : []), ...(v.videoWidth ? [['Width and height', `${v.videoWidth} × ${v.videoHeight}`] as [string, string]] : [])]) }
  const broken = <div className="files__preview"><Signal level="caution">{shownName(entry.name)} could not be played: it is damaged, or in a form this window does not know.</Signal></div>
  return frame({
    state: '', views: null, save: null, saving: false, editable: false, menu: [], size: entry.size, modified: entry.modified, facts, notice: null,
    body: kind === 'image' || kind === 'svg' ? <PictureView url={url} name={shownName(entry.name)} broken={<NotDrawn where={session} entry={entry} />} onSize={(w, h) => { if (!TIFF.test(entry.name)) setFacts([['Width and height', `${w} × ${h}`]]) }} onStep={onStep} />
      : kind === 'pdf' ? <PdfPages url={url} name={entry.name} onPages={(n) => setFacts([['Pages', String(n)]])} />
      : bad ? broken
      : kind === 'video' ? <div className="files__preview files__media"><video controls src={url} onLoadedMetadata={heard} onError={() => setBad(true)} /></div>
      : kind === 'audio' ? <div className="files__preview files__media"><audio controls src={url} aria-label={entry.name} onLoadedMetadata={heard} onError={() => setBad(true)} /></div>
      : ARCHIVE.test(entry.name) ? <ArchiveView where={session} entry={entry} onFacts={setFacts} onOpen={onOpen} />
      : <div className="files__preview"><Empty icon={FileQuestionMark} title="Demido does not show this kind of file" text={`${kindOf(entry)}${entry.size ? `, ${shortSize(entry.size)}` : ''}. ${here ? 'A program of this computer may know it.' : 'Open it with a program of your own: its path says where it is.'}`}
          action={<>{here ? <Button variant="primary" onClick={() => outside(session, entry, 'open')}><Icon icon={SquareArrowOutUpRight} size="sm" />Open with another program</Button> : <Button onClick={() => void copyText(joined(folder.replace(/\/$/, ''), entry.path))}>Copy its path</Button>}<Button variant="ghost" onClick={() => download(session, [entry])}>Download</Button></>} /></div>,
  })
}

/* ───────── in a small bar: beside a conversation ───────── */

/** The ways to see it, where there is no room for them side by side. */
export function ViewMenu<T extends string>({ value, onChange, options, said }: { said?: string; value: T; onChange: (v: T) => void; options: { value: T; label: string }[] }) {
  return <Menu align="end" trigger={<Button size="sm" variant="ghost" className="files__view-menu">{said ?? options.find((o) => o.value === value)?.label ?? 'View'}<Icon icon={ChevronDown} size="sm" /></Button>} items={options.map((o) => ({ label: o.label, checked: o.value === value, onSelect: () => onChange(o.value) }))} />
}

function Bar({ session, entry, parts, onRenamed, onDeleted, bare }: { session: string; entry: FolderEntry; parts: Parts; onRenamed: (e: FolderEntry) => void; onDeleted: () => void; bare?: boolean }) {
  const [asking, setAsking] = useState(false)
  const gone = () => void remove([thingOf(session, entry)]).then((all) => { if (all.length) onDeleted() })
  const menu: MenuEntry[] = [
    ...parts.menu,
    ...(parts.menu.length ? [{ kind: 'sep' as const }] : []),
    { label: 'Rename…', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setAsking(true) },
    { label: 'Download', lead: <Icon icon={Download} size="sm" />, onSelect: () => download(session, [entry]) },
    { label: 'Copy the path', lead: <Icon icon={ClipboardCopy} size="sm" />, onSelect: () => void copyText(entry.path) },
    { kind: 'sep' },
    { label: 'Delete', hint: 'can be put back', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: gone },
  ]
  return (
    <section className="files__bared" data-notice={parts.notice ? '' : undefined} aria-label="File">
      <header className="files__bared-head">
        {!bare && <span className="chat__title">{shownName(entry.name)}</span>}
        <span className="files__bared-facts" title={parts.modified ? `Changed ${longTime(parts.modified)}` : undefined} aria-live="polite">{parts.state || [shortSize(parts.size), parts.modified ? shortTime(parts.modified) : ''].filter(Boolean).join(' · ')}</span>
        {parts.views && <ViewMenu {...parts.views} />}
        <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label={`More for ${entry.name}`}><Icon icon={Ellipsis} size="sm" /></Button>} items={menu} />
        {parts.editable && <Button size="sm" variant="primary" disabled={!parts.save} onClick={() => parts.save?.()} title="Save (Ctrl+S, or ⌘S on a Mac)">Save</Button>}
      </header>
      {parts.notice}
      {parts.body}
      {asking && <NameIt title={`Rename ${told(entry.name)}`} text="A new name, or a new place in the folder. A file that is there keeps its place." initial={entry.path} action="Rename"
        done={async (to) => { try { onRenamed(await rename(session, entry.path, to)); return null } catch (e) { return taken(e, to) } }} onClose={() => setAsking(false)} />}
      <Questions />
    </section>
  )
}

/** A file, shown as what it is. */
/** A file as the core knows it. One that was named by an address only is asked about first: its name does not say what is in it,
    and what is no text must not be opened as text. Null while it is asked. */
function useKnown(session: string, entry: FolderEntry): FolderEntry | null {
  const guessed = entry.modified === null && entry.shown_as === 'text', of = `${session}\u0000${entry.path}`
  const [got, setGot] = useState<{ of: string; entry: FolderEntry } | null>(null)
  useEffect(() => {
    if (!guessed) return
    let alive = true
    // One that is not there is opened as it was named: what went wrong is said where it is read.
    aboutFile(session, entry.path).then((a) => a.entry).catch(() => entry).then((e) => { if (alive) setGot({ of, entry: e ?? entry }) })
    return () => { alive = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [guessed, of])
  return !guessed ? entry : got?.of === of ? got.entry : null
}

export function Viewer(props: ViewerProps) {
  const entry = useKnown(props.session, props.entry)
  return entry ? <Known {...props} entry={entry} /> : <p className="app-empty files__reading"><Glyph name="task-running" busy /> Opening…</p>
}
function Known({ session, entry, folder, onRenamed, onDeleted, onOpen, spot, onStep, bare, frame }: ViewerProps) {
  const kind = entry.shown_as ?? 'other'
  const around = frame ?? ((parts: Parts) => <Bar session={session} entry={entry} parts={parts} onRenamed={onRenamed} onDeleted={onDeleted} bare={bare} />)
  if (CANVAS.test(entry.name)) return <Suspense fallback={<p className="app-empty files__reading"><Glyph name="task-running" busy /> Opening the board…</p>}><Canvas key={entry.path} where={session} entry={entry} onOpen={onOpen} frame={around} /></Suspense>
  if (kind === 'markdown' || kind === 'html' || kind === 'text') return <TextFile session={session} entry={entry} onOpen={onOpen} spot={spot} frame={around} />
  return <ShownFile session={session} entry={entry} folder={folder} onOpen={onOpen} onStep={onStep} frame={around} />
}
