/* What stands at the left of the Vault: the notes by their folders, the tags one inside another, and what a search found, each
   line of it to be opened where it stands. All three are the same list Files has (rows.tsx): it folds, takes the keyboard, and
   draws only what is in view. */
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { Hash, SearchX } from 'lucide-react'
import { vaultTags, type Found, type NoteSummary, type Place } from '@/data/places'
import { useFolderTick, type FolderEntry } from '@/data/session-files'
import { setSetting, useSetting } from '@/data/settings'
import { Button, Signal, Empty, Icon, Skeleton, type MenuEntry } from '@/ui'
import { shortTime } from '@/ui/format'
import { FileList } from '@/features/files/list'
import type { FileRow, Order } from '@/features/files/listing'
import { entryAt, kindOf } from '@/features/files/kinds'
import type { VaultActs } from '@/features/files/acts'
import { Marked, Rows, useChosen, type TreeRow } from '@/features/files/rows'

const NONE: string[] = []
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })
/** Folders first; then by what was asked for, and by name where that is the same, as the core sorts a folder: the notes come
    from the vault's index, not from a folder's listing. */
export function sorted(entries: FolderEntry[], { by, down }: Order): FolderEntry[] {
  const way = down ? -1 : 1
  const kinds = by === 'kind' ? new Map(entries.map((e) => [e, kindOf(e)])) : null
  return [...entries].sort((a, b) => {
    if ((a.kind === 'folder') !== (b.kind === 'folder')) return a.kind === 'folder' ? -1 : 1
    const first = by === 'size' ? a.size - b.size : by === 'changed' ? (a.modified ?? 0) - (b.modified ?? 0) : by === 'kind' ? names.compare(kinds!.get(a)!, kinds!.get(b)!) : 0
    return (first || names.compare(a.name, b.name)) * way
  })
}
const folderEntry = (path: string): FolderEntry => ({ name: path.slice(path.lastIndexOf('/') + 1), path, kind: 'folder', shown_as: null, size: 0, modified: null })

/** The notes as rows, folders first, only what is in an open folder. `folders`: those that are there without a note in them. */
export function notesTree(notes: NoteSummary[], files: string[], folders: string[], open: ReadonlySet<string>, order: Order): FileRow[] {
  const inside = new Map<string, FolderEntry[]>([['', []]])
  const title = new Map<string, string>()
  const folder = (path: string) => {
    if (inside.has(path)) return
    inside.set(path, [])
    const up = path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : ''
    folder(up)
    inside.get(up)!.push(folderEntry(path))
  }
  const put = (e: FolderEntry) => { const up = e.path.includes('/') ? e.path.slice(0, e.path.lastIndexOf('/')) : ''; folder(up); inside.get(up)!.push(e) }
  for (const f of folders) folder(f)
  for (const n of notes) { title.set(n.path, n.title); put({ ...entryAt(n.path), size: n.size, modified: n.modified }) }
  for (const f of files) put(entryAt(f))
  // A folder changed when what is in it last did.
  if (order.by === 'changed') for (const [path, list] of [...inside].sort((a, b) => b[0].length - a[0].length)) {
    const last = Math.max(0, ...list.map((e) => e.modified ?? 0)), up = path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : ''
    if (path) inside.get(up)!.find((e) => e.path === path)!.modified = last || null
  }
  const out: FileRow[] = []
  const add = (path: string, depth: number) => {
    for (const e of sorted(inside.get(path)!, order)) {
      const isOpen = e.kind === 'folder' ? open.has(e.path) : undefined
      out.push({ key: e.path, name: title.get(e.path) ?? e.name, depth, folder: e.kind === 'folder', open: isOpen, entry: e })
      if (isOpen) add(e.path, depth + 1)
    }
  }
  add('', 0)
  return out
}

/** Every folder on the way to a note. */
export const foldersTo = (path: string) => path.split('/').slice(0, -1).map((_, i, all) => all.slice(0, i + 1).join('/'))

export function NotesTree({ place, notes, files, folders, order, path, vault, onOpen, onRenamed, onDeleted }: {
  place: Place; notes: NoteSummary[]; files: string[]; folders: string[]; order: Order; path: string; vault: VaultActs
  onOpen: (e: FolderEntry) => void; onRenamed: (from: string, to: FolderEntry) => void; onDeleted: (path: string) => void
}) {
  const kept = `ui.vault.open.${place.id}`
  const open = useSetting(kept, NONE)
  const set = useMemo(() => new Set(open), [open])
  const fold = (p: string, on: boolean) => { const next = on ? [...open, p] : open.filter((x) => x !== p); setSetting(kept, next.length ? next : undefined) }
  // The note that is open is there to be seen, in whatever folder it is.
  useEffect(() => {
    const way = foldersTo(path).filter((f) => !set.has(f))
    if (way.length) setSetting(kept, [...open, ...way])
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path, kept])
  const rows = useMemo(() => notesTree(notes, files, folders, set, order), [notes, files, folders, set, order])
  const links = useMemo(() => new Map(notes.map((n) => [n.path, n.links_in])), [notes])
  const chosen = useChosen(useMemo(() => rows.map((r) => r.key), [rows]))
  return <FileList where={`place:${place.id}`} place={place} path="" into={place.name} rows={rows} chosen={chosen} current={path || null} quick vault={vault} label="Notes"
    onOpen={onOpen} onFold={fold} onRenamed={onRenamed} onDeleted={onDeleted}
    end={(r) => (order.by === 'changed' && r.entry.modified ? <span className="vault__n">{shortTime(r.entry.modified)}</span> : links.get(r.key) ? <span className="vault__n" title={`${links.get(r.key)} ${links.get(r.key) === 1 ? 'link leads' : 'links lead'} here`}>{links.get(r.key)}</span> : null)} />
}

/* ───────── tags ───────── */

interface TagRow extends TreeRow { tag: string; notes: number }
/** The tags as a tree: `row/2` stands under `row`, also when no note has `row` alone, and one that has others under it counts
    every note that has one of them, as a search for it finds them. */
export function tagTree(tags: { tag: string; notes: number }[], notes: readonly Pick<NoteSummary, 'tags'>[], shut: ReadonlySet<string>): TagRow[] {
  const said = new Map(tags.map((t) => [t.tag, t.notes])), under = new Map<string, Set<string>>()
  for (const { tag } of tags) {
    const parts = tag.split('/')
    for (let i = 0; i < parts.length; i++) {
      const above = parts.slice(0, i).join('/'), here = parts.slice(0, i + 1).join('/')
      if (!under.has(above)) under.set(above, new Set())
      under.get(above)!.add(here)
    }
  }
  const many = new Map<string, number>()
  for (const n of notes) {
    const has = new Set(n.tags.flatMap((t) => t.split('/').map((_, i, all) => all.slice(0, i + 1).join('/'))))
    for (const t of has) many.set(t, (many.get(t) ?? 0) + 1)
  }
  const rows: TagRow[] = []
  const add = (above: string, depth: number) => {
    for (const tag of [...(under.get(above) ?? [])].sort(names.compare)) {
      const folder = under.has(tag), open = folder ? !shut.has(tag) : undefined
      rows.push({ key: tag, name: tag.slice(tag.lastIndexOf('/') + 1), depth, folder, open, tag, notes: folder ? Math.max(many.get(tag) ?? 0, said.get(tag) ?? 0) : said.get(tag) ?? 0 })
      if (open) add(tag, depth + 1)
    }
  }
  add('', 0)
  return rows
}
export function Tags({ placeId, notes, current, onTag }: { placeId: string; notes: readonly NoteSummary[]; current: string | null; onTag: (tag: string) => void }) {
  const tick = useFolderTick(`place:${placeId}`)
  const [tags, setTags] = useState<{ tag: string; notes: number }[] | null>(null)
  const [shut, setShut] = useState<ReadonlySet<string>>(new Set())
  useEffect(() => { let alive = true; vaultTags(placeId).then((t) => { if (alive) setTags(t) }, () => { if (alive) setTags((was) => was ?? []) }); return () => { alive = false } }, [placeId, tick])
  const rows = useMemo(() => tagTree(tags ?? [], notes, shut), [tags, notes, shut])
  const chosen = useChosen(useMemo(() => rows.map((r) => r.key), [rows]))
  if (!tags) return <Skeleton rows={3} lead />
  return <Rows rows={rows} label="Tags" chosen={chosen} current={current} quick flat={!rows.some((r) => r.folder)} empty={<p className="vault__none vault__first">No tags yet. Write #a-tag in a note.</p>}
    onPress={(r) => onTag(r.tag)} onOpen={(r) => onTag(r.tag)} onFold={(r, on) => setShut((was) => { const next = new Set(was); if (on) next.delete(r.tag); else next.add(r.tag); return next })}
    draw={(r) => <><span className="files__sign"><Icon icon={Hash} size="sm" /></span><span className="files__name" dir="auto">{r.name}</span><span className="vault__n">{r.notes}</span></>} />
}

/* ───────── what a search found ───────── */

interface FoundRow extends TreeRow { path: string; line: number; said?: string; n?: number }
/** The words of a search that stand in a text: those that ask for a tag or a folder do not. */
export const wordsSought = (q: string) => [...q.matchAll(/"([^"]+)"|(\S+)/g)].map((m) => m[1] ?? m[2]!).filter((w) => !/^-?(tag|path|file):/i.test(w)).map((w) => w.toLocaleLowerCase())
/** A long line from a little before the first word that was sought, so that the word is in view. */
export function near(text: string, words: string[]): string {
  const at = Math.min(...words.map((w) => text.toLocaleLowerCase().indexOf(w)).filter((i) => i >= 0))
  if (!Number.isFinite(at) || at < 24) return text
  const from = text.lastIndexOf(' ', at - 12)
  return `… ${text.slice(from < 0 ? at - 12 : from + 1)}`
}

/** No more than this many notes come from one search. */
const MOST_FOUND = 100
export function Results({ found, problem, onAgain, q, path, onOpen, menu }: { found: Found[] | null; problem?: string; onAgain?: () => void; q: string; path: string; onOpen: (path: string, line: number) => void; menu?: (path: string) => MenuEntry[] }): ReactNode {
  const [shut, setShut] = useState<ReadonlySet<string>>(new Set())
  const words = useMemo(() => wordsSought(q), [q])
  const rows = useMemo(() => (found ?? []).flatMap((f): FoundRow[] => {
    const open = f.lines.length ? !shut.has(f.path) : undefined
    return [{ key: f.path, name: f.title, depth: 0, folder: f.lines.length > 0, open, path: f.path, line: f.lines[0]?.line ?? 0, n: f.lines.length },
      ...(open ? f.lines.map((l): FoundRow => ({ key: `${f.path}\u0000${l.line}`, name: l.text, depth: 1, folder: false, path: f.path, line: l.line, said: near(l.text.trim(), words) })) : [])]
  }), [found, shut, words])
  const chosen = useChosen(useMemo(() => rows.map((r) => r.key), [rows]))
  if (!found) return <Skeleton rows={6} />
  if (problem) return <Signal level="caution" actions={onAgain && <Button size="sm" onClick={onAgain}>Try again</Button>}>The notes could not be searched. {problem}</Signal>
  return <>{found.length >= MOST_FOUND && <p className="vault__none vault__first">The first {MOST_FOUND} notes. Write more to find fewer.</p>}<Rows rows={rows} label="What was found" chosen={chosen} current={path || null} quick onPress={(r) => onOpen(r.path, r.line)} onOpen={(r) => onOpen(r.path, r.line)} menu={menu && ((r) => menu(r.path))}
    onFold={(r, on) => setShut((was) => { const next = new Set(was); if (on) next.delete(r.path); else next.add(r.path); return next })}
    empty={<Empty icon={SearchX} title="No note has that" text={'Words, a “phrase” in quotes, tag:garden and path:journal can be put together.'} />}
    draw={(r) => (r.said !== undefined ? <span className="files__name vault__said" dir="auto" title={r.name}><Marked text={r.said} words={words} /></span>
      : <><span className="files__name" dir="auto"><Marked text={r.name} words={words} /></span>{r.n ? <span className="vault__n">{r.n}</span> : null}</>)} /></>
}
