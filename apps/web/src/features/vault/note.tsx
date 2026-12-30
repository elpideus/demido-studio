/* A note that is open: its name, to be changed where it stands; its text, in an editor that shows it as it reads; and at the
   right what is known of it: its properties, its headings, what links to it and what it links to. A note is saved as it is
   written, over the version that was read: when something else wrote it meanwhile, the person chooses. */
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import { BookOpen, Code2, LayoutTemplate, Link2, Link2Off, MessagesSquare, Plus, Star } from 'lucide-react'
import { CoreProblem, isGone } from '@/data/core'
import { readNote, resolveLink, upload, type NoteShown, type NoteSummary, type Place, type VaultSettings } from '@/data/places'
import { useHolds } from '@/data/holds'
import { draftKey, fileUrl, readText, sameText, saveText, useDrafts, whyRead, useFolderTick, useFolderTicks, type Draft } from '@/data/session-files'
import { setting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { open as openWindow } from '@/desktop/store'
import { Button, Icon, Signal, Skeleton, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { count, plural, shortSize } from '@/ui/format'
import { isSend, useKeysHere } from '@/ui/keys'
import { Fact, FactList, Fold, List, Row } from '@/ui/list'
import { Main } from '@/ui/screen'
import { When } from '@/features/files/about'
import { forItsName, useActs, type VaultActs } from '@/features/files/acts'
import { entryAt, freeName } from '@/features/files/kinds'
import { make, rename as renameIt, taken, writing, type Carried } from '@/features/files/ops'
import { InDetails } from '@/features/files/slot'
import type { NoteHooks } from './editor'
import { fromBytes, headingsOf, isNote, isOurs, lineStart, linkName, noteName, noteUrl, resolver, wordsIn, type Heading } from './links'
import { joined, Properties, split } from './properties'
import { FIRST, PickTemplate, putInto, templateSet, templatesIn, type TemplateSet } from './templates'

const NoteEditor = lazy(() => import('./editor'))
const GraphView = lazy(() => import('./graph'))

interface Loaded { text: string; version: string | null; /** Why it is only read here, when it is. */ only: string | null }

/* ───────── what could not be saved ───────── */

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
export function saveTheRest() {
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

/** A file that could not be read or written, because it is not there. */
const missing = (e: unknown) => (isGone(e) ? 'gone' as const : null)

/* ───────── the note ───────── */

/** Where in the note to go once it is shown: a line, a heading, or its first or last letter, to write there. */
export interface GoTo { line?: number; offset?: number; anchor?: string; write?: 'start' | 'end' }

export interface NoteViewProps {
  place: Place; path: string; notes: NoteSummary[]; files: string[]; settings: VaultSettings | null
  goTo: GoTo | null
  /** Back and forward, before the name. */
  lead: ReactNode
  vault: VaultActs
  starred: boolean; onStar: () => void
  asking: boolean; onAsk: () => void
  onTag: (tag: string) => void
  /** `write`: the name was given with Enter, and the keyboard goes on in the note. */
  onRenamed: (from: string, to: string, write?: boolean) => void
  /** It is there no more: deleted, here or by something else. */
  onGone: () => void
}

export function NoteView({ place, path, notes, files, settings, goTo, lead, vault, starred, onStar, asking, onAsk, onTag, onRenamed, onGone }: NoteViewProps) {
  const where = `place:${place.id}`
  const navigate = useNavigate()
  const tick = useFolderTick(where)
  const [loaded, setLoaded] = useState<Loaded | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [text, setText] = useState('')
  const [shown, setShown] = useState<NoteShown | null>(null)
  const [changedOnDisk, setChangedOnDisk] = useState(false)
  // The file is not there any more, though the note is still on the screen: something else deleted or moved it.
  const [lost, setLost] = useState(false)
  const [source, setSource] = useState(false)
  const [at, setAt] = useState<{ pos: number } | null>(null)
  const [line, setLine] = useState(0)
  const [title, setTitle] = useState('')
  const [editorKey, setEditorKey] = useState(0)
  const flush = useRef<(() => void) | null>(null), put = useRef<((words: string) => void) | null>(null)
  const [templates, setTemplates] = useState<TemplateSet | null>(null)
  useHolds(() => { flush.current?.(); return useDrafts.getState().drafts[draftKey(where, path)] ? 'typed' : null })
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
      const kept = mine && !sameText(mine.text, got.text) ? mine : null
      if (mine && !kept) keep(null)
      // Written before and not saved: shown as it was left. When the file changed since, the person chooses.
      versionRef.current = kept?.version ?? got.version
      textRef.current = kept?.text ?? got.text
      dirty.current = Boolean(kept)
      setLoaded({ text: textRef.current, version: versionRef.current, only: kept ? null : whyRead('This note', got) })
      setText(textRef.current)
      setChangedOnDisk(Boolean(kept && kept.version !== got.version))
      setLost(false)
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
      let got = await readText(where, path, 0).catch(missing)
      // Some programs write a file by taking it away first, and a move made here is a moment ahead of this: looked for twice.
      if (got === 'gone') { await new Promise((r) => window.setTimeout(r, 1200)); if (!alive) return; got = await readText(where, path, 0).catch(missing) }
      if (alive && got) setLost(got === 'gone')
      if (!alive || !got || got === 'gone' || got.version === had || dirty.current || flying.current || versionRef.current !== had) return
      versionRef.current = got.version; textRef.current = got.text
      setLoaded({ text: got.text, version: got.version, only: whyRead('This note', got) }); setText(got.text); setEditorKey((k) => k + 1)
    })
    return () => { alive = false }
  }, [tick])
  // Sent to a line, an offset or a heading once it is shown.
  const went = useRef<GoTo | null>(null)
  useEffect(() => {
    if (!loaded || !goTo || went.current === goTo) return
    went.current = goTo
    const t = loaded.text
    const to = (pos: number) => setAt({ pos: Math.max(0, pos - (source ? 0 : t.length - split(t).body.length)) })
    if (goTo.write) setAt({ pos: goTo.write === 'end' ? t.length : 0 })
    else if (goTo.offset !== undefined) to(fromBytes(t, goTo.offset))
    else if (goTo.line) to(lineStart(t, goTo.line))
    else if (goTo.anchor) {
      const want = goTo.anchor.split('#').at(-1)!.replace(/^\^/, '').trim().toLowerCase()
      const lines = t.split('\n')
      const i = lines.findIndex((l) => (/^#{1,6}\s/.test(l) && l.replace(/^#+\s*/, '').trim().toLowerCase() === want) || l.trim().endsWith(`^${want}`))
      if (i >= 0) to(lineStart(t, i + 1))
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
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
        setLost(false)
      } catch (e) {
        const changed = e instanceof CoreProblem && e.code === 'changed'
        if (gone.current) notSaved(place.id, path, changed ? CHANGED : (e as Error).message)
        else if (changed) setChangedOnDisk(true)
        else if (missing(e) === 'gone') setLost(true)
        else toast(`${name} was not saved. ${(e as Error).message}`, undefined, 'task-failed')
      }
    }
    flying.current = run().finally(() => { flying.current = null })
    await flying.current
  }, [where, path, name, keep, place.id])
  const changed = (next: string) => {
    if (next === textRef.current || versionRef.current === null) return
    textRef.current = next
    setText(next)
    dirty.current = true
    keep({ text: next, version: versionRef.current, asWritten: true })
    if (saving.current) clearTimeout(saving.current)
    // Saved as it is written, a moment after the typing rests.
    saving.current = setTimeout(() => void save(), 900)
  }
  useEffect(() => {
    gone.current = false
    const off = writing(async () => { flush.current?.(); await save() })
    // Moved or deleted meanwhile, what is not saved went with it: saved here, it would come back under its old name.
    return () => { off(); flush.current?.(); gone.current = true; if (dirty.current && useDrafts.getState().drafts[key]) void save() }
  }, [save, key])
  /** A note that was taken away is made again, with what it says here. */
  const putBack = async () => {
    flush.current?.()
    try { await make(where, path, 'file') } catch (e) { toast(`It was not put back. ${(e as Error).message}`, undefined, 'task-failed'); return }
    dirty.current = true
    await save(true)
  }
  const letGo = () => { flush.current?.(); keep(null); dirty.current = false; onGone() }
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
    const url = (p: string) => `/vault/${encodeURIComponent(place.id)}/${p.split('/').map(encodeURIComponent).join('/')}${anchor ? `#${encodeURIComponent(anchor)}` : ''}`
    if (to && !isOurs(to)) { navigate(`/files?place=${encodeURIComponent(place.id)}&open=${encodeURIComponent(to)}`); return }
    if (to) { if (newWindow && setting('appearance.desktop', true)) openWindow(url(to), { fresh: true }); else navigate(url(to)); return }
    // Not there yet: made where Obsidian's settings say, and opened.
    try {
      const { would_be } = await resolveLink(place.id, target, path)
      const made = await make(where, would_be, 'file')
      toast(`${made.name.replace(/\.md$/i, '')} made.`, undefined, 'task-done')
      navigate(url(made.path), { state: { write: 'end' } satisfies GoTo })
    } catch (e) {
      toast(`The note was not made. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }, [resolve, path, place.id, where, navigate])
  const hooks: NoteHooks = useMemo(() => ({
    resolve: (t) => resolve(t, path),
    urlOf: (p) => fileUrl(where, p),
    textOf: async (p) => (await readText(where, p, 0)).text,
    follow: (t, a, w) => void follow(t, a, w),
    tag: onTag,
    notes: () => notes.map((n) => ({ title: n.title, path: n.path, aliases: n.aliases, link: linkName(n.path, path, resolve) })),
    linkTo: (dragged) => {
      try {
        const what = JSON.parse(dragged) as Carried, all = [what, ...(what.also ?? [])]
        return all.every((t) => t.where === where) ? all.filter((t) => t.kind === 'file').map((t) => `${isNote(t.path) ? '' : '!'}[[${linkName(t.path, path, resolve)}]]`) : null
      } catch { return null }
    },
    // Beside the note, or where Obsidian's settings keep such files.
    put: async (file) => {
      const own = path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '', set = settings?.attachments ?? ''
      const folder = /^\.\/?/.test(set) ? [own, set.replace(/^\.\/?/, '')].filter(Boolean).join('/') : set.replace(/^\/+|\/+$/g, '')
      const taken = new Set(files.filter((f) => (f.includes('/') ? f.slice(0, f.lastIndexOf('/')) : '') === folder).map((f) => f.slice(f.lastIndexOf('/') + 1)))
      const name = taken.has(file.name) ? freeName(file.name, taken, '') : file.name
      try {
        const made = await upload(where, folder, name === file.name ? file : new File([file], name, { type: file.type }))
        useFolderTicks.getState().bump(where)
        return `![[${made.name}]]`
      } catch (e) { toast(`${file.name} was not put in the vault. ${(e as Error).message}`, undefined, 'task-failed'); return null }
    },
  }), [resolve, path, where, follow, notes, files, settings, onTag])

  /** Escape leaves the name as it was. The field is left before the old name is drawn in it, so it is said here. */
  const nameLeft = useRef(false), entered = useRef(false)
  const rename = async () => {
    const write = entered.current
    entered.current = false
    if (nameLeft.current) { nameLeft.current = false; return }
    const want = title.trim()
    if (!want || want === name) { setTitle(name); if (write) setAt({ pos: 0 }); return }
    if (/[#|^:[\]\\/]/.test(want)) { toast('A note\'s name cannot hold # | ^ : [ ] / or \\: links would not work.', undefined, 'task-failed'); setTitle(name); return }
    flush.current?.()
    await save()
    const folder = path.includes('/') ? path.slice(0, path.lastIndexOf('/') + 1) : ''
    try {
      // What is typed while it is renamed goes on under the new name: it is carried there with the note.
      const moved = await renameIt(where, path, `${folder}${want}.md`)
      dirty.current = false
      onRenamed(path, moved.path, write)
    } catch (e) {
      const why = taken(e, `${want}.md`)
      toast(why.endsWith('already.') ? why : `Not renamed. ${why}`, undefined, 'task-failed')
      setTitle(name)
    }
  }
  const linkIt = async (m: NoteShown['unlinked'][number]) => {
    try {
      const other = await readText(where, m.from, 0), only = whyRead(m.title, other)
      if (only) throw new Error(only)
      const start = fromBytes(other.text, m.start), end = fromBytes(other.text, m.end)
      const said = other.text.slice(start, end)
      const link = linkName(path, m.from, resolve)
      const written = `${other.text.slice(0, start)}[[${link}${said.toLowerCase() === link.toLowerCase() ? '' : `|${said}`}]]${other.text.slice(end)}`
      await saveText(where, m.from, written, other.version!)
      toast(`Linked in ${m.title}.`, undefined, 'task-done')
    } catch (e) {
      toast(`Not linked. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  /* what is known of it */
  const below = text.length - body.length
  const headings = useMemo(() => headingsOf(text), [text])
  const goLine = (n: number) => setAt({ pos: Math.max(0, lineStart(text, n) - (source ? 0 : below)) })
  const firstLine = source ? 0 : text.slice(0, below).split('\n').length - 1
  const under = headings.filter((h) => h.line <= line + firstLine).at(-1)
  const words = useMemo(() => wordsIn(body), [body])

  const nameBox = useRef<HTMLInputElement>(null), root = useRef<HTMLDivElement>(null)
  const summary = notes.find((n) => n.path === path)
  const entry = { ...entryAt(path), size: summary?.size ?? 0, modified: summary?.modified ?? null }
  const acts = useActs({ where, place, vault, onOpen: () => {}, onRenamed: (from, to) => onRenamed(from, to.path), onDeleted: () => { dirty.current = false; onGone() } })
  // "Rename" goes to the name that stands above it.
  useEffect(() => { if (acts.naming) { acts.setNaming(null); window.requestAnimationFrame(() => { nameBox.current?.focus(); nameBox.current?.select() }) } }, [acts])
  const toggle = () => { flush.current?.(); setSource((s) => !s) }
  useKeysHere(root, true, (e) => {
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'e') toggle()
    else if (forItsName(e)) acts.setNaming(path)
    else return
    e.preventDefault()
  })
  /** A template goes where the cursor is, and its properties to the note's. The editor writes them both, so that both are undone. */
  const putTemplate = async (from: string, set: TemplateSet) => {
    try {
      const template = await readText(where, from, 0)
      flush.current?.()
      const { front: next, words } = putInto(textRef.current, template.text, name, set)
      put.current?.(words)
      if (next !== split(textRef.current).front) { changed(joined(next, split(textRef.current).body)); if (source) setEditorKey((k) => k + 1) }
    } catch (e) { toast(`Not put in the note. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const firstTemplate = async (set: TemplateSet) => {
    try {
      const made = await make(where, [set.folder, 'New template.md'].filter(Boolean).join('/'), 'file')
      await saveText(where, made.path, FIRST, '*')
      navigate(noteUrl(place.id, made.path), { state: { write: 'end' } satisfies GoTo })
    } catch (e) { toast(`Not made. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const menu: MenuEntry[] = [
    { label: source ? 'Show it as it reads' : 'Show its source', hint: 'Ctrl+E', lead: <Icon icon={source ? BookOpen : Code2} size="sm" />, onSelect: toggle },
    { label: 'Put a template in it…', lead: <Icon icon={LayoutTemplate} size="sm" />, disabled: !loaded || Boolean(loaded.only), onSelect: () => void templateSet(where).then(setTemplates) },
    { label: 'Copy a link to it', lead: <Icon icon={Link2} size="sm" />, onSelect: () => void copyText(`[[${linkName(path, '', resolve)}]]`) },
    ...acts.menu([entry]).slice(1),
  ]
  const folder = path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : ''
  const nameField = <span className="vault__name-room" data-name={title || ' '}><input ref={nameBox} className="vault__name" aria-label="The note's name" title={settings && !settings.update_links ? "Links to it are not changed with its name: Obsidian's setting" : undefined} size={1} value={title} spellCheck={false} dir="auto"
    onChange={(e) => setTitle(e.target.value)} onBlur={() => void rename()} onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); entered.current = true; e.currentTarget.blur() } if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); nameLeft.current = true; setTitle(name); e.currentTarget.blur() } }} /></span>
  if (problem) return (
    <Main title={name} lead={lead}>
      <div className="app-page"><div className="app-page__inner"><Signal level="caution" actions={<Button size="sm" onClick={() => { setProblem(null); void read() }}>Try again</Button>}>{name} could not be opened. {problem}</Signal></div></div>
    </Main>
  )
  return (
    <>
      <Main flush lead={lead} title={nameField} sub={folder ? <span dir="auto">{folder}</span> : undefined} menu={menu} actions={<>
        <Tip label={starred ? 'Take its star off' : 'Star it: it stands above the notes'} side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={starred} aria-label="Star" onClick={onStar}><Icon icon={Star} /></Button></Tip>
        <Tip label="Ask Demido about this note" side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={asking} aria-label="Ask Demido about this note" onClick={onAsk}><Icon icon={MessagesSquare} /></Button></Tip>
        <Tip label={source ? 'Show it as it reads (Ctrl+E)' : 'Show its source (Ctrl+E)'} side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={source} aria-label="Source" onClick={toggle}><Icon icon={Code2} /></Button></Tip>
      </>}>
        <div ref={root} className="vault__note" data-notice={lost || changedOnDisk || loaded?.only ? '' : undefined}>
          {loaded?.only && <div className="files__notice"><Signal level="note">{loaded.only}</Signal></div>}
          {lost && (
            <div className="files__notice"><Signal level="caution" actions={<><Button size="sm" onClick={() => void putBack()}>Put it back</Button><Button size="sm" variant="ghost" onClick={letGo}>Close it</Button></>}>
              This note is not there any more: another program deleted it, moved it or gave it another name. What you see is what it said last.
            </Signal></div>
          )}
          {changedOnDisk && !lost && (
            <div className="files__notice"><Signal level="caution" actions={<><Button size="sm" onClick={() => void takeDisk()}>Take what is on disk</Button><Button size="sm" variant="ghost" onClick={() => void save(true)}>Keep mine, over it</Button></>}>
              This note was changed on disk while you were writing it (Obsidian, a model, another program). Choose which to keep.
            </Signal></div>
          )}
          <div className="vault__scroll">
            {!loaded ? <div className="files__reading"><Skeleton rows={6} /></div> : (
              <Suspense fallback={<div className="files__reading"><Skeleton rows={6} /></div>}>
                <NoteEditor key={`${path}:${editorKey}:${source}`} text={source ? text : body} readOnly={Boolean(loaded.only)} source={source} hooks={hooks} flush={flush} put={put} at={at} onLine={setLine} onSource={toggle}
                  onChange={(t) => changed(source ? t : joined(front, t))} onSave={() => void save()} />
              </Suspense>
            )}
          </div>
        </div>
      </Main>
      <InDetails>
        {loaded && !source && <Fold id="vault.props" title="Properties">
          <Properties front={front ?? ''} readOnly={Boolean(loaded.only)} onFollow={(t) => void follow(t, '', false)} onTag={onTag} onChange={(f) => changed(joined(front === null && !f.trim() ? null : f, body))} />
        </Fold>}
        {headings.length > 0 && <Fold id="vault.outline" title="Outline"><Outline headings={headings} under={under} onGo={goLine} /></Fold>}
        <Links shown={shown} onOpenAt={(p, n) => (p === path ? goLine(n) : navigate(noteUrl(place.id, p), { state: { line: n } }))} onFollow={(t) => void follow(t, '', false)} onLinkIt={(m) => void linkIt(m)} />
        <Fold id="vault.around" title="Around it" shut>
          <Suspense fallback={<Skeleton rows={3} />}><GraphView placeId={place.id} focus={path} small shows={AROUND} onOpen={(p, w) => (w && isNote(p) && setting('appearance.desktop', true) ? openWindow(noteUrl(place.id, p), { fresh: true }) : void follow(p, '', false))} /></Suspense>
        </Fold>
        <Fold id="vault.about" title="About it">
          <FactList>
            <Fact name="Words">{count(words)}</Fact>
            <Fact name="Letters">{count([...body].length)}</Fact>
            <Fact name="Size">{shortSize(new TextEncoder().encode(text).length)}</Fact>
            <When name="Changed" at={summary?.modified} />
            <Fact name="In" title={path}>{folder.split('/').at(-1) || place.name}</Fact>
          </FactList>
        </Fold>
      </InDetails>
      {acts.dialogs}
      {templates && <PickTemplate title="Put a template in the note" folder={templates.folder} templates={templatesIn(notes, templates.folder).filter((n) => n.path !== path)} onClose={() => setTemplates(null)} onPick={(n) => void putTemplate(n.path, templates)} onFirst={() => void firstTemplate(templates)} />}
    </>
  )
}
const AROUND = { far: '1' as const, files: true, missing: true, tags: false }

/* ───────── at the right ───────── */

function Outline({ headings, under, onGo }: { headings: Heading[]; under?: Heading; onGo: (line: number) => void }) {
  const top = Math.min(...headings.map((h) => h.level))
  return <List label="Outline">{headings.map((h) => (
    <button key={`${h.line}:${h.text}`} type="button" className="vault__heading" data-item={h.text} aria-current={h === under ? 'true' : undefined} style={{ '--depth': h.level - top } as React.CSSProperties} title={h.text} dir="auto" onClick={() => onGo(h.line)}>{h.text}</button>
  ))}</List>
}

function Links({ shown, onOpenAt, onFollow, onLinkIt }: { shown: NoteShown | null; onOpenAt: (path: string, line: number) => void; onFollow: (target: string) => void; onLinkIt: (m: NoteShown['unlinked'][number]) => void }) {
  if (!shown) return <Fold id="vault.in" title="Linked here"><Skeleton rows={2} /></Fold>
  const out = new Map<string, NoteShown['links'][number]>()
  for (const l of shown.links) { const id = l.to ?? l.target; if (id && id !== shown.path && !out.has(id)) out.set(id, l) }
  const there = [...out.values()].filter((l) => l.to), missing = [...out.values()].filter((l) => !l.to)
  return (
    <>
      <Fold id="vault.in" title="Linked here" end={shown.backlinks.length || undefined}>
        {!shown.backlinks.length ? <p className="vault__none">No note links here yet.</p> : (
          <List label="Linked here">{shown.backlinks.map((m) => <Row key={`${m.from}:${m.start}`} title={m.title} onSelect={() => onOpenAt(m.from, m.line)}><Said text={m.text} /></Row>)}</List>
        )}
      </Fold>
      {out.size > 0 && <Fold id="vault.out" title="Links from it" end={out.size}>
        <List label="Links from it">
          {there.map((l) => <Row key={l.to} title={noteName(l.to!)} end={isNote(l.to!) ? undefined : l.to!.split('.').at(-1)} onSelect={() => onFollow(l.target || l.to!)} name={l.to!} menu={[{ label: 'Open', onSelect: () => onFollow(l.target) }, { label: `Go to it in this note`, hint: `line ${l.line}`, onSelect: () => onOpenAt(shown.path, l.line) }]} />)}
          {missing.map((l) => <Row key={l.target} title={l.target} quiet lead={<Icon icon={Link2Off} size="sm" />} onSelect={() => onOpenAt(shown.path, l.line)} menu={[{ label: 'Make this note', lead: <Icon icon={Plus} size="sm" />, onSelect: () => onFollow(l.target) }, { label: 'Go to it in this note', hint: `line ${l.line}`, onSelect: () => onOpenAt(shown.path, l.line) }]} />)}
        </List>
        {missing.length > 0 && <p className="vault__none">{out.size === 1 ? 'It is' : missing.length === 1 ? 'One of them is' : `${plural(missing.length, 'note')} of them are`} not there yet.</p>}
      </Fold>}
      {shown.unlinked.length > 0 && <Fold id="vault.named" title="Named, not linked" end={shown.unlinked.length} shut>
        <List label="Named, not linked">{shown.unlinked.map((m) => (
          <div key={`${m.from}:${m.start}`} className="vault__named">
            <Row title={m.title} onSelect={() => onOpenAt(m.from, m.line)}><Said text={m.text} /></Row>
            <Tip label={`Make it a link, in ${m.title}`}><Button size="sm" variant="ghost" iconOnly aria-label={`Link it, in ${m.title}`} onClick={() => onLinkIt(m)}><Icon icon={Link2} size="sm" /></Button></Tip>
          </div>
        ))}</List>
      </Fold>}
    </>
  )
}
const Said = ({ text }: { text: string }) => <span className="vault__line" dir="auto">{text}</span>
