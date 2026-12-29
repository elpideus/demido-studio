/* The Vault (DECISIONS I9, research note 46): a vault's notes, Obsidian's Markdown read and written as Obsidian does.
   Down the side the vault, a search, the notes by folder and the tags; in the middle a note, its properties above it
   and its text in an editor that shows it as it reads; beside it what links to it, what names it without a link, its
   headings and its links; and the vault's graph. A note is saved as it is written, over the version that was read:
   when something else wrote it meanwhile, the person chooses. */
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Route, Routes, useLocation, useNavigate, useParams } from 'react-router'
import { BookOpen, ChevronDown, ChevronRight, Code2, FilePlus, FolderOpen, Hash, Link2, ListTree, Network, PanelRight, Search, Trash2 } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { CoreProblem, useCore } from '@/data/core'
import { deleteFile, draftKey, fileUrl, newFile, putBack, readText, renameFile, saveText, useDrafts, useFolderTick, watchFolders, type Draft } from '@/data/session-files'
import { listNotes, readNote, readPlaces, resolveLink, searchNotes, usePlaces, vaultTags, watchPlaces, type Found, type NoteShown, type NoteSummary, type Place, type VaultSettings } from '@/data/places'
import { open as openWindow } from '@/desktop/store'
import { setting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, ContextMenu, Empty, Glyph, Icon, Segmented, Select, Signal, Tip, type MenuEntry } from '@/ui'
import { isSend } from '@/ui/keys'
import { InStep } from '@/features/files/in-step'
import { joined, Properties, split } from './properties'
import type { NoteHooks } from './editor'

const NoteEditor = lazy(() => import('./editor'))
const GraphView = lazy(() => import('./graph'))

const LAST = 'demido.vault.last'
const enc = (path: string) => path.split('/').map(encodeURIComponent).join('/')

/* ───────── links, as the core follows them ───────── */

/** Which file a link means, read as the core reads it (`vaults/index.rs`): the path from the root, then from the
    note's folder, then by name whatever its capitals, the one beside the note first, then the shortest path. */
export function resolver(paths: string[]) {
  const files = new Set(paths)
  const names = new Map<string, string[]>()
  const name = (p: string) => p.slice(p.lastIndexOf('/') + 1).toLowerCase()
  for (const p of paths) {
    const n = name(p)
    names.set(n, [...(names.get(n) ?? []), p])
    if (n.endsWith('.md')) names.set(n.slice(0, -3), [...(names.get(n.slice(0, -3)) ?? []), p])
  }
  const folder = (p: string) => (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '')
  const normal = (p: string) => {
    const out: string[] = []
    for (const part of p.split('/')) {
      if (!part || part === '.') continue
      if (part === '..') { if (!out.length) return null; out.pop() } else out.push(part)
    }
    return out.join('/')
  }
  return (target: string, from: string): string | null => {
    const t = target.trim().replace(/^\/+/, '')
    if (!t) return files.has(from) ? from : null
    const exact = (p: string) => (files.has(p) ? p : files.has(`${p}.md`) ? `${p}.md` : null)
    const direct = exact(t)
    if (direct) return direct
    const beside = normal(`${folder(from)}/${t}`)
    if (beside && exact(beside)) return exact(beside)
    const lower = t.toLowerCase()
    let found = [...(names.get(name(lower)) ?? [])]
    if (lower.includes('/')) found = found.filter((p) => p.toLowerCase().endsWith(lower) || p.toLowerCase().endsWith(`${lower}.md`))
    found.sort((a, b) => Number(folder(b) === folder(from)) - Number(folder(a) === folder(from)) || a.split('/').length - b.split('/').length || a.length - b.length || a.localeCompare(b))
    return found[0] ?? null
  }
}

/** The name a link to a note would use, from another: its own name when that leads there, else its path. */
function linkName(to: string, from: string, resolve: (t: string, f: string) => string | null): string {
  const bare = to.replace(/\.md$/i, '')
  const short = bare.slice(bare.lastIndexOf('/') + 1)
  return resolve(short, from) === to ? short : bare
}

/* ───────── the side ───────── */

interface Tree { folders: Map<string, Tree>; notes: NoteSummary[] }
function treeOf(notes: NoteSummary[]): Tree {
  const root: Tree = { folders: new Map(), notes: [] }
  for (const n of notes) {
    const parts = n.path.split('/')
    let at = root
    for (const p of parts.slice(0, -1)) {
      if (!at.folders.has(p)) at.folders.set(p, { folders: new Map(), notes: [] })
      at = at.folders.get(p)!
    }
    at.notes.push(n)
  }
  return root
}

function Folder({ name, tree, depth, open, onOpen, folded, setFolded, prefix }: { name: string | null; tree: Tree; depth: number; open: string | null; onOpen: (p: string) => void; folded: Set<string>; setFolded: (f: Set<string>) => void; prefix: string }) {
  const out = name === null || !folded.has(prefix)
  const toggle = () => { const next = new Set(folded); if (next.has(prefix)) next.delete(prefix); else next.add(prefix); setFolded(next) }
  return (
    <>
      {name !== null && (
        <li>
          <button type="button" className="d-row d-row--compact" style={{ paddingInlineStart: `calc(var(--d-space-8) + ${depth - 1}rem)` }} aria-expanded={out} onClick={toggle}>
            <span className="d-row__lead"><Icon icon={out ? ChevronDown : ChevronRight} size="sm" /></span>
            <span className="d-row__text"><span className="d-row__title">{name}</span></span>
          </button>
        </li>
      )}
      {out && [...tree.folders.entries()].sort(([a], [b]) => a.localeCompare(b)).map(([n, t]) => <Folder key={n} name={n} tree={t} depth={depth + 1} open={open} onOpen={onOpen} folded={folded} setFolded={setFolded} prefix={prefix ? `${prefix}/${n}` : n} />)}
      {out && [...tree.notes].sort((a, b) => a.title.localeCompare(b.title)).map((n) => (
        <li key={n.path}>
          <button type="button" className="d-row d-row--compact" style={{ paddingInlineStart: `calc(var(--d-space-8) + ${depth}rem)` }} aria-current={n.path === open ? 'true' : undefined} onClick={() => onOpen(n.path)}>
            <span className="d-row__text"><span className="d-row__title">{n.title}</span></span>
            {n.links_in > 0 && <span className="d-row__meta">{n.links_in}</span>}
          </button>
        </li>
      ))}
    </>
  )
}

function Tags({ placeId, onTag }: { placeId: string; onTag: (tag: string) => void }) {
  const tick = useFolderTick(`place:${placeId}`)
  const [tags, setTags] = useState<{ tag: string; notes: number }[] | null>(null)
  useEffect(() => { let alive = true; vaultTags(placeId).then((t) => { if (alive) setTags(t) }, () => {}); return () => { alive = false } }, [placeId, tick])
  if (!tags) return <p className="app-empty"><Glyph name="task-running" busy /></p>
  if (!tags.length) return <p className="app-empty">No tags yet. Write #a-tag in a note, or give it a tags property.</p>
  // Nested tags under their parents, as Obsidian shows them.
  return (
    <ul className="d-list">
      {tags.map((t) => {
        const depth = t.tag.split('/').length - 1
        return (
          <li key={t.tag}>
            <button type="button" className="d-row d-row--compact" style={{ paddingInlineStart: `calc(var(--d-space-8) + ${depth}rem)` }} onClick={() => onTag(t.tag)}>
              <span className="d-row__lead"><Icon icon={Hash} size="sm" /></span>
              <span className="d-row__text"><span className="d-row__title">{depth ? t.tag.slice(t.tag.lastIndexOf('/') + 1) : t.tag}</span></span>
              <span className="d-row__meta">{t.notes}</span>
            </button>
          </li>
        )
      })}
    </ul>
  )
}

function Results({ found, onOpen }: { found: Found[] | null; onOpen: (path: string, line: number) => void }) {
  if (!found) return <p className="app-empty"><Glyph name="task-running" busy /> Searching…</p>
  if (!found.length) return <p className="app-empty">No note matches.</p>
  return (
    <ul className="d-list vault__found">
      {found.map((f) => (
        <li key={f.path}>
          <button type="button" className="d-row vault__found-row" onClick={() => onOpen(f.path, f.lines[0]?.line ?? 0)}>
            <span className="d-row__text">
              <span className="d-row__title">{f.title}</span>
              {f.lines.map((l) => <span key={l.line} className="d-row__sub">{l.text}</span>)}
            </span>
          </button>
        </li>
      ))}
    </ul>
  )
}

/* ───────── a note ───────── */

/** A byte offset of a UTF-8 text (as the core gives places) as a place in the JavaScript string. */
function fromBytes(text: string, bytes: number): number {
  const enc = new TextEncoder()
  let count = 0
  for (let i = 0; i < text.length; i++) {
    if (count >= bytes) return i
    const code = text.codePointAt(i)!
    count += enc.encode(String.fromCodePoint(code)).length
    if (code > 0xffff) i++
  }
  return text.length
}

function Beside({ shown, onOpenAt, onLinkIt }: { shown: NoteShown | null; onOpenAt: (path: string, at: { line?: number; offset?: number }) => void; onLinkIt: (m: NoteShown['unlinked'][number]) => void }) {
  const [view, setView] = useState<'links' | 'outline'>('links')
  if (!shown) return <aside className="vault__beside"><p className="app-empty"><Glyph name="task-running" busy /></p></aside>
  const missing = shown.links.filter((l) => !l.to && l.target)
  return (
    <aside className="vault__beside" aria-label="Beside the note">
      <Segmented label="Show" small fill value={view} onChange={setView} options={[{ value: 'links', label: 'Links' }, { value: 'outline', label: 'Outline' }]} />
      {view === 'links' ? (
        <div className="vault__beside-scroll">
          <p className="d-list__label"><Icon icon={Link2} size="sm" /> Linked here · {shown.backlinks.length}</p>
          {!shown.backlinks.length ? <p className="app-empty">No note links here yet.</p> : (
            <ul className="d-list">
              {shown.backlinks.map((m) => (
                <li key={`${m.from}:${m.start}`}>
                  <button type="button" className="d-row vault__mention" onClick={() => onOpenAt(m.from, { line: m.line })}>
                    <span className="d-row__text"><span className="d-row__title">{m.title}</span><span className="d-row__sub">{m.text}</span></span>
                  </button>
                </li>
              ))}
            </ul>
          )}
          <p className="d-list__label">Named, not linked · {shown.unlinked.length}</p>
          {!shown.unlinked.length ? <p className="app-empty">No note names it without a link.</p> : (
            <ul className="d-list">
              {shown.unlinked.map((m) => (
                <li key={`${m.from}:${m.start}`} className="vault__mention-row">
                  <button type="button" className="d-row vault__mention" onClick={() => onOpenAt(m.from, { line: m.line })}>
                    <span className="d-row__text"><span className="d-row__title">{m.title}</span><span className="d-row__sub">{m.text}</span></span>
                  </button>
                  <Button size="sm" variant="ghost" onClick={() => onLinkIt(m)}>Link it</Button>
                </li>
              ))}
            </ul>
          )}
          {missing.length > 0 && <>
            <p className="d-list__label">Links to notes not there yet</p>
            <ul className="d-list">{missing.map((l) => <li key={l.start} className="d-row d-row--compact"><span className="d-row__text"><span className="d-row__title d-text-tertiary">{l.target}</span></span><span className="d-row__meta">line {l.line}</span></li>)}</ul>
          </>}
        </div>
      ) : (
        <div className="vault__beside-scroll">
          {!shown.headings.length ? <p className="app-empty">No headings.</p> : (
            <ul className="d-list">
              {shown.headings.map((h) => (
                <li key={`${h.line}:${h.text}`}><button type="button" className="d-row d-row--compact" style={{ paddingInlineStart: `calc(var(--d-space-8) + ${h.level - 1}rem)` }} onClick={() => onOpenAt(shown.path, { line: h.line })}><span className="d-row__text"><span className="d-row__title">{h.text}</span></span></button></li>
              ))}
            </ul>
          )}
        </div>
      )}
    </aside>
  )
}

interface Loaded { text: string; version: string | null }

const noteUrl = (place: string, path: string) => `/vault/${encodeURIComponent(place)}/${enc(path)}`
const noteName = (path: string) => path.slice(path.lastIndexOf('/') + 1).replace(/\.md$/i, '')

/** Says that a note nobody looks at any more was not saved, and leads back to it. Its words are kept until then. */
function notSaved(place: string, path: string, why: string) {
  toast(`${noteName(path)} was not saved. ${why} What you wrote is kept.`, {
    label: 'Open it',
    run: () => { if (setting('appearance.desktop', true)) openWindow(noteUrl(place, path)); else window.location.hash = noteUrl(place, path) },
  }, 'task-failed')
}
const CHANGED = 'Something else changed it meanwhile.'

/** Notes written in just before the page went away are saved now: a note is saved as it is written, and the page did
    not have the time. One that was changed since waits for the person, who is told. */
let savedTheRest = false
const resting = new Map<string, Promise<void>>()
function saveTheRest() {
  if (savedTheRest) return
  savedTheRest = true
  const { drafts, put } = useDrafts.getState()
  for (const [key, d] of Object.entries(drafts)) {
    const [where, path] = key.split('\u0000')
    if (!d.asWritten || !where.startsWith('place:') || !path) continue
    resting.set(key, saveText(where, path, d.text, d.version).then(
      () => { if (useDrafts.getState().drafts[key] === d) put(key, null) },
      (e: Error) => notSaved(where.slice(6), path, e instanceof CoreProblem && e.code === 'changed' ? CHANGED : e.message),
    ).finally(() => resting.delete(key)))
  }
}

function NoteView({ place, path, notes, files, settings, goTo, beside, onBeside }: { place: Place; path: string; notes: NoteSummary[]; files: string[]; settings: VaultSettings | null; goTo: { line?: number; offset?: number; anchor?: string } | null; beside: boolean; onBeside: () => void }) {
  const where = `place:${place.id}`
  const navigate = useNavigate()
  const tick = useFolderTick(where)
  const [loaded, setLoaded] = useState<Loaded | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [text, setText] = useState('')
  const [shown, setShown] = useState<NoteShown | null>(null)
  const [changedOnDisk, setChangedOnDisk] = useState(false)
  const [source, setSource] = useState(false)
  const [at, setAt] = useState<number | null>(null)
  const [title, setTitle] = useState('')
  const [editorKey, setEditorKey] = useState(0)
  const flush = useRef<(() => void) | null>(null)
  const saving = useRef<ReturnType<typeof setTimeout> | null>(null)
  /** The save that is under way: the next one waits for it, since it is written over the version that one made. */
  const flying = useRef<Promise<void> | null>(null)
  const gone = useRef(false)
  // What is written and not saved is kept with the edits of Files, under the same name: neither loses the other's.
  const key = draftKey(where, path)
  const keep = useCallback((d: Draft | null) => useDrafts.getState().put(key, d), [key])
  const versionRef = useRef<string | null>(null)
  const textRef = useRef('')
  const dirty = useRef(false)
  const name = noteName(path)
  const resolve = useMemo(() => resolver([...notes.map((n) => n.path), ...files]), [notes, files])

  const read = useCallback(async () => {
    try {
      await resting.get(key)
      const got = await readText(where, path, 0)
      const mine = useDrafts.getState().drafts[key]
      const kept = mine && mine.text !== got.text ? mine : null
      if (mine && !kept) keep(null)
      // Written before and not saved: shown as it was left. When the file changed since, the person chooses.
      versionRef.current = kept?.version ?? got.version
      textRef.current = kept?.text ?? got.text
      dirty.current = Boolean(kept)
      setLoaded({ text: textRef.current, version: versionRef.current })
      setText(textRef.current)
      setChangedOnDisk(Boolean(kept && kept.version !== got.version))
      setProblem(null)
      setEditorKey((k) => k + 1)
      if (kept && kept.version === got.version) saving.current = setTimeout(() => void save(), 900)
    } catch (e) {
      setProblem((e as Error).message)
    }
  }, [where, path, key, keep])
  useEffect(() => { setLoaded(null); setTitle(name); void read() }, [path])
  // What links here, read again when the vault changes.
  useEffect(() => {
    let alive = true
    const later = window.setTimeout(() => { readNote(place.id, path).then((s) => { if (alive) setShown(s) }, () => {}) }, 250)
    return () => { alive = false; window.clearTimeout(later) }
  }, [place.id, path, tick])
  // Written on disk by something else: read again if nothing is waiting to be saved; else the person chooses. (Not from
  // what is read here: a save of this note's own may be on its way. The core says whether it is over the same version.)
  useEffect(() => {
    if (!loaded) return
    let alive = true
    void Promise.resolve(flying.current).then(async () => {
      if (!alive) return
      if (dirty.current) { void save(); return }
      const had = versionRef.current
      const got = await readText(where, path, 0).catch(() => null)
      if (!alive || !got || got.version === had || dirty.current || flying.current || versionRef.current !== had) return
      versionRef.current = got.version; textRef.current = got.text
      setLoaded({ text: got.text, version: got.version }); setText(got.text); setEditorKey((k) => k + 1)
    })
    return () => { alive = false }
  }, [tick])
  // Sent to a line, an offset or a heading once it is shown.
  useEffect(() => {
    if (!loaded || !goTo) return
    const t = loaded.text
    if (goTo.offset !== undefined) setAt(fromBytes(t, goTo.offset))
    else if (goTo.line) setAt(t.split('\n').slice(0, goTo.line - 1).join('\n').length + (goTo.line > 1 ? 1 : 0))
    else if (goTo.anchor) {
      const want = goTo.anchor.split('#').at(-1)!.replace(/^\^/, '').trim().toLowerCase()
      const lines = t.split('\n')
      const i = lines.findIndex((l) => (/^#{1,6}\s/.test(l) && l.replace(/^#+\s*/, '').trim().toLowerCase() === want) || l.trim().endsWith(`^${want}`))
      if (i >= 0) setAt(lines.slice(0, i).join('\n').length + (i ? 1 : 0))
    }
  }, [loaded, goTo])

  const save = useCallback(async (over = false) => {
    if (saving.current) { clearTimeout(saving.current); saving.current = null }
    while (flying.current) await flying.current
    if (!dirty.current || versionRef.current === null) return
    const now = textRef.current
    const run = async () => {
      try {
        const saved = await saveText(where, path, now, over ? '*' : versionRef.current!)
        versionRef.current = saved.version
        dirty.current = textRef.current !== now
        keep(dirty.current ? { text: textRef.current, version: saved.version, asWritten: true } : null)
        setChangedOnDisk(false)
      } catch (e) {
        const changed = e instanceof CoreProblem && e.code === 'changed'
        if (gone.current) notSaved(place.id, path, changed ? CHANGED : (e as Error).message)
        else if (changed) setChangedOnDisk(true)
        else toast(`${name} was not saved. ${(e as Error).message}`, undefined, 'task-failed')
      }
    }
    flying.current = run().finally(() => { flying.current = null })
    await flying.current
  }, [where, path, name, keep, place.id])
  const changed = (next: string) => {
    if (next === textRef.current) return
    textRef.current = next
    setText(next)
    dirty.current = true
    if (versionRef.current !== null) keep({ text: next, version: versionRef.current, asWritten: true })
    if (saving.current) clearTimeout(saving.current)
    // Saved as it is written, a moment after the typing rests.
    saving.current = setTimeout(() => void save(), 900)
  }
  useEffect(() => {
    gone.current = false
    return () => { flush.current?.(); gone.current = true; if (dirty.current) void save() }
  }, [save])
  /** What is on disk, in place of what was written here; which can still be had back. */
  const takeDisk = async () => {
    const mine = useDrafts.getState().drafts[key]
    keep(null)
    dirty.current = false
    await read()
    if (mine) toast('This is the note as it is on disk.', { label: 'Back to mine', run: () => { keep(mine); if (gone.current) navigate(noteUrl(place.id, path)); else void read() } })
  }

  const { front, body } = split(text)
  const follow = useCallback(async (target: string, anchor: string, newWindow: boolean) => {
    const to = target ? resolve(target, path) : path
    const url = (p: string) => `/vault/${encodeURIComponent(place.id)}/${enc(p)}${anchor ? `#${encodeURIComponent(anchor)}` : ''}`
    if (to && !/\.md$/i.test(to)) { navigate(`/files?place=${encodeURIComponent(place.id)}&open=${encodeURIComponent(to)}`); return }
    if (to) { if (newWindow && setting('appearance.desktop', true)) openWindow(url(to), { fresh: true }); else navigate(url(to)); return }
    // Not there yet: made where Obsidian's settings say, and opened.
    try {
      const { would_be } = await resolveLink(place.id, target, path)
      const made = await newFile(where, would_be)
      toast(`${made.name.replace(/\.md$/i, '')} made.`, undefined, 'task-done')
      navigate(url(made.path))
    } catch (e) {
      toast(`The note was not made. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }, [resolve, path, place.id, where, navigate])
  const hooks: NoteHooks = useMemo(() => ({
    resolve: (t) => resolve(t, path),
    urlOf: (p) => fileUrl(where, p),
    textOf: async (p) => (await readText(where, p, 0)).text,
    follow: (t, a, w) => void follow(t, a, w),
    tag: (t) => navigate(`/vault/${encodeURIComponent(place.id)}?q=${encodeURIComponent(`tag:${t}`)}`),
    notes: () => notes.map((n) => ({ title: n.title, path: n.path, aliases: n.aliases, link: linkName(n.path, path, resolve) })),
  }), [resolve, path, where, follow, notes, place.id, navigate])

  /** Escape leaves the name as it was. The field is left before the old name is drawn in it, so it is said here. */
  const nameLeft = useRef(false)
  const rename = async () => {
    if (nameLeft.current) { nameLeft.current = false; return }
    const want = title.trim()
    if (!want || want === name) { setTitle(name); return }
    if (/[#|^:[\]\\/]/.test(want)) { toast('A note\'s name cannot hold # | ^ : [ ] / or \\: links would not work.', undefined, 'task-failed'); setTitle(name); return }
    flush.current?.()
    await save()
    const folder = path.includes('/') ? path.slice(0, path.lastIndexOf('/') + 1) : ''
    try {
      const moved = await renameFile(where, path, `${folder}${want}.md`)
      // Typed while it was renamed: it goes on under the new name.
      if (dirty.current && versionRef.current !== null) {
        useDrafts.getState().put(draftKey(where, moved.path), { text: textRef.current, version: versionRef.current, asWritten: true })
        keep(null)
        dirty.current = false
      }
      navigate(`/vault/${encodeURIComponent(place.id)}/${enc(moved.path)}`, { replace: true })
    } catch (e) {
      toast(`Not renamed. ${(e as Error).message}`, undefined, 'task-failed')
      setTitle(name)
    }
  }
  const remove = async () => {
    flush.current?.()
    await save()
    const mine = useDrafts.getState().drafts[key]
    try {
      const deleted = await deleteFile(where, path)
      dirty.current = false
      navigate(`/vault/${encodeURIComponent(place.id)}`)
      toast(`${name} deleted.`, { label: 'Put it back', run: () => void putBack(where, deleted.id).then(() => { if (mine) keep(mine) }, (e: Error) => toast(`Not put back. ${e.message}`, undefined, 'task-failed')) }, 'task-done')
    } catch (e) {
      toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const linkIt = async (m: NoteShown['unlinked'][number]) => {
    try {
      const other = await readText(where, m.from, 0)
      const start = fromBytes(other.text, m.start), end = fromBytes(other.text, m.end)
      const said = other.text.slice(start, end)
      const link = linkName(path, m.from, resolve)
      const written = `${other.text.slice(0, start)}[[${link}${said.toLowerCase() === link.toLowerCase() ? '' : `|${said}`}]]${other.text.slice(end)}`
      await saveText(where, m.from, written, other.version ?? '*')
      toast(`Linked in ${m.title}.`, undefined, 'task-done')
    } catch (e) {
      toast(`Not linked. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const menu: MenuEntry[] = [
    { label: source ? 'Show it as it reads' : 'Show its source', lead: <Icon icon={Code2} size="sm" />, onSelect: () => { flush.current?.(); setSource(!source) } },
    { label: 'Open its folder in Files', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: () => navigate(`/files?place=${encodeURIComponent(place.id)}&open=${encodeURIComponent(path)}`) },
    { kind: 'sep' },
    { label: 'Delete', hint: 'can be put back', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void remove() },
  ]
  if (problem) return <section className="vault__note"><Signal level="caution">{problem}</Signal></section>
  if (!loaded) return <section className="vault__note"><p className="app-empty"><Glyph name="task-running" busy /> Reading {name}…</p></section>
  return (
    <div className={`vault__open${beside ? ' vault__open--beside' : ''}`}>
      <section className="vault__note" aria-label={name}>
        <header className="vault__note-head">
          <input className="vault__title" aria-label="The note's name" value={title} onChange={(e) => setTitle(e.target.value)} onBlur={() => void rename()} onKeyDown={(e) => { if (isSend(e)) e.currentTarget.blur(); if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); nameLeft.current = true; setTitle(name); e.currentTarget.blur() } }} />
          <span className="d-type-caption d-text-tertiary vault__where">{path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : place.name}{settings && !settings.update_links ? ' · links not updated on rename (Obsidian\'s setting)' : ''}</span>
          <span className="app-spacer" />
          <Tip label={source ? 'Show it as it reads' : 'Show its source'}><Button size="sm" variant="ghost" iconOnly pressed={source} aria-label="Source" onClick={() => { flush.current?.(); setSource(!source) }}><Icon icon={Code2} size="sm" /></Button></Tip>
          <Tip label="Its links and outline"><Button size="sm" variant="ghost" iconOnly pressed={beside} aria-label="Beside the note" onClick={onBeside}><Icon icon={PanelRight} size="sm" /></Button></Tip>
          <ContextMenu items={menu}><Button size="sm" variant="ghost">More</Button></ContextMenu>
        </header>
        {changedOnDisk && (
          <Signal level="caution" actions={<><Button size="sm" onClick={() => void takeDisk()}>Take what is on disk</Button><Button size="sm" variant="ghost" onClick={() => void save(true)}>Keep mine, over it</Button></>}>
            This note was changed on disk while you were writing it (Obsidian, a model, another program). Choose which to keep.
          </Signal>
        )}
        <div className="vault__scroll">
          {!source && front !== null && <Properties front={front} readOnly={false} onFollow={(t) => void follow(t, '', false)} onChange={(f) => changed(joined(f, body))} />}
          <Suspense fallback={<p className="app-empty"><Glyph name="task-running" busy /></p>}>
            <NoteEditor key={`${path}:${editorKey}:${source}`} text={source ? text : body} readOnly={false} source={source} hooks={hooks} flush={flush} at={at}
              onChange={(t) => changed(source ? t : joined(front, t))} onSave={() => void save()} />
          </Suspense>
        </div>
      </section>
      {beside && <Beside shown={shown} onLinkIt={(m) => void linkIt(m)} onOpenAt={(p, where2) => (p === path ? setAt(where2.line ? text.split('\n').slice(0, where2.line - 1).join('\n').length + (where2.line > 1 ? 1 : 0) : 0) : navigate(`/vault/${encodeURIComponent(place.id)}/${enc(p)}`, { state: where2 }))} />}
    </div>
  )
}

/* ───────── the vault ───────── */

function VaultHome({ place, notes, onOpen, onNew }: { place: Place; notes: NoteSummary[]; onOpen: (p: string) => void; onNew: () => void }) {
  const recent = [...notes].sort((a, b) => (b.modified ?? 0) - (a.modified ?? 0)).slice(0, 12)
  return (
    <section className="vault__note vault__home" aria-label={place.name}>
      <div className="vault__scroll">
        <div className="vault__home-body">
          <h1 className="d-type-title">{place.name}</h1>
          <p className="d-text-secondary">{notes.length.toLocaleString()} {notes.length === 1 ? 'note' : 'notes'}{place.keep_in_step ? `${place.in_step?.held ? ' · to be kept in step with' : ' · kept in step with'} ${place.keep_in_step}` : place.obsidian ? ' · an Obsidian vault, where it is' : ''}</p>
          <div className="app-row"><Button onClick={onNew}><Icon icon={FilePlus} size="sm" />New note</Button></div>
          {recent.length > 0 && <>
            <p className="d-list__label">Changed lately</p>
            <ul className="d-list">{recent.map((n) => <li key={n.path}><button type="button" className="d-row" onClick={() => onOpen(n.path)}><span className="d-row__text"><span className="d-row__title">{n.title}</span><span className="d-row__sub">{n.path.includes('/') ? n.path.slice(0, n.path.lastIndexOf('/')) : 'At the top'}{n.tags.length ? ` · #${n.tags.slice(0, 3).join(' #')}` : ''}</span></span><span className="d-row__meta">{n.modified ? new Date(n.modified).toLocaleDateString() : ''}</span></button></li>)}</ul>
          </>}
          {!notes.length && <Empty icon={BookOpen} title="No notes yet" text="Make one, or drop Markdown files into the vault in Files." />}
        </div>
      </div>
    </section>
  )
}

function Vault() {
  const params = useParams()
  const location = useLocation()
  const navigate = useNavigate()
  const places = usePlaces((s) => s.places)
  const vaults = (places ?? []).filter((p) => p.kind === 'vault')
  const id = params.place ?? localStorage.getItem(LAST) ?? 'vault'
  const place = vaults.find((v) => v.id === id) ?? vaults[0]
  const path = (() => { const raw = params['*'] ?? ''; try { return decodeURIComponent(raw) } catch { return raw } })()
  const tick = useFolderTick(place ? `place:${place.id}` : '')
  const [listed, setListed] = useState<{ notes: NoteSummary[]; settings: VaultSettings; files: string[] } | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [side, setSide] = useState<'notes' | 'tags'>('notes')
  const [folded, setFolded] = useState<Set<string>>(new Set())
  const [view, setView] = useState<'note' | 'graph'>('note')
  const [beside, setBeside] = useState(() => localStorage.getItem('demido.vault.beside') !== 'no')
  const q = new URLSearchParams(location.search).get('q') ?? ''
  const [typed, setTyped] = useState(q)
  const [found, setFound] = useState<Found[] | null>(null)
  useEffect(() => { watchFolders(); watchPlaces(); if (!places) void readPlaces(); saveTheRest() }, [])
  useEffect(() => { if (place) localStorage.setItem(LAST, place.id) }, [place])
  useEffect(() => { setTyped(q) }, [q])
  useEffect(() => {
    if (!place) return
    let alive = true
    const later = window.setTimeout(() => { listNotes(place.id).then((l) => { if (alive) { setListed(l); setProblem(null) } }, (e: Error) => { if (alive) setProblem(e.message) }) }, listed ? 300 : 0)
    return () => { alive = false; window.clearTimeout(later) }
  }, [place?.id, tick])
  useEffect(() => {
    if (!place || !typed.trim()) { setFound(null); return }
    let alive = true
    setFound(null)
    const later = window.setTimeout(() => { searchNotes(place.id, typed).then((f) => { if (alive) setFound(f) }, () => { if (alive) setFound([]) }) }, 200)
    return () => { alive = false; window.clearTimeout(later) }
  }, [place?.id, typed, tick])
  const openNote = (p: string, at?: { line?: number }) => { setView('note'); navigate(`/vault/${encodeURIComponent(place!.id)}/${enc(p)}${location.search}`, { state: at ?? null }) }
  const newNote = async () => {
    if (!place || !listed) return
    const base = listed.settings.new_notes === 'folder' && listed.settings.new_notes_folder ? `${listed.settings.new_notes_folder.replace(/^\/+|\/+$/g, '')}/` : listed.settings.new_notes === 'current' && path.includes('/') ? path.slice(0, path.lastIndexOf('/') + 1) : ''
    let n = 0
    const taken = new Set(listed.notes.map((x) => x.path.toLowerCase()))
    let name = `${base}Untitled.md`
    while (taken.has(name.toLowerCase())) name = `${base}Untitled ${++n}.md`
    try { const made = await newFile(`place:${place.id}`, name); openNote(made.path) } catch (e) { toast(`Not made. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const anchor = decodeURIComponent(location.hash.replace(/^#/, ''))
  const goTo = (location.state as { line?: number } | null) ?? (anchor ? { anchor } : null)
  const tree = useMemo(() => treeOf(listed?.notes ?? []), [listed])
  if (!places) return <div className="app-empty"><Glyph name="task-running" busy /> Reading the vaults…</div>
  if (!place) return <Empty icon={BookOpen} title="No vault" text="Make a vault, or open an Obsidian vault, in Files." />
  return (
    <div className="app-split vault">
      <aside className="app-side" aria-label="The vault">
        <div className="app-side__head vault__side-head">
          {vaults.length > 1 ? <Select label="Vault" value={place.id} onChange={(v) => navigate(`/vault/${encodeURIComponent(v)}`)} options={vaults.map((v) => ({ value: v.id, label: v.name }))} /> : <span className="d-type-headline">{place.name}</span>}
          <Tip label="New note"><Button size="sm" variant="ghost" iconOnly aria-label="New note" onClick={() => void newNote()}><Icon icon={FilePlus} size="sm" /></Button></Tip>
          <Tip label="The graph"><Button size="sm" variant="ghost" iconOnly aria-label="The graph" pressed={view === 'graph'} onClick={() => setView(view === 'graph' ? 'note' : 'graph')}><Icon icon={Network} size="sm" /></Button></Tip>
        </div>
        <label className="d-input-wrap">
          <Icon icon={Search} />
          <input className="d-input" type="search" placeholder="Search: words, &quot;a phrase&quot;, tag:a, path:a" aria-label="Search the notes" value={typed} onChange={(e) => setTyped(e.target.value)} />
        </label>
        <InStep brief place={place} />
        {!typed.trim() && <Segmented label="Show" small fill value={side} onChange={setSide} options={[{ value: 'notes', label: 'Notes' }, { value: 'tags', label: 'Tags' }]} />}
        <div className="app-side__scroll">
          {problem ? <Signal level="caution">{problem}</Signal>
            : typed.trim() ? <Results found={found} onOpen={(p, line) => openNote(p, { line })} />
            : side === 'tags' ? <Tags placeId={place.id} onTag={(t) => setTyped(`tag:${t}`)} />
            : !listed ? <p className="app-empty"><Glyph name="task-running" busy /> Reading the notes…</p>
            : <ul className="d-list"><Folder name={null} tree={tree} depth={0} open={path} onOpen={(p) => openNote(p)} folded={folded} setFolded={setFolded} prefix="" /></ul>}
        </div>
        <div className="app-side__foot"><span className="d-type-caption d-text-tertiary"><Icon icon={ListTree} size="sm" /> {listed ? `${listed.notes.length.toLocaleString()} notes` : ''}{place.keep_in_step ? (place.in_step?.held ? ' · not in step now' : ' · in step') : ''}</span></div>
      </aside>
      {view === 'graph' ? (
        <Suspense fallback={<p className="app-empty"><Glyph name="task-running" busy /></p>}>
          <GraphView placeId={place.id} focus={path || null} onOpen={(p, w) => { if (/\.md$/i.test(p)) { if (w) setView('note'); openNote(p) } else navigate(`/files?place=${encodeURIComponent(place.id)}&open=${encodeURIComponent(p)}`) }} />
        </Suspense>
      ) : path ? (
        <NoteView key={`${place.id}:${path}`} place={place} path={path} notes={listed?.notes ?? []} files={listed?.files ?? []} settings={listed?.settings ?? null} goTo={goTo}
          beside={beside} onBeside={() => { localStorage.setItem('demido.vault.beside', beside ? 'no' : 'yes'); setBeside(!beside) }} />
      ) : (
        <VaultHome place={place} notes={listed?.notes ?? []} onOpen={(p) => openNote(p)} onNew={() => void newNote()} />
      )}
    </div>
  )
}

function VaultPage() {
  const core = useCore()
  if (core.state !== 'ready') return <Empty icon={BookOpen} title="The vault needs Demido running" text="Its notes are on the computer Demido runs on, read by Demido's core." />
  return (
    <Routes>
      <Route path=":place/*" element={<Vault />} />
      <Route path="*" element={<Vault />} />
    </Routes>
  )
}

export const feature: Feature = { id: 'vault', title: 'Vault', icon: BookOpen, group: 'work', order: 3, path: 'vault', Page: VaultPage }
