/* A session's folder, or a place of Files (DECISIONS I8): what is in it, and each file, through the core.

   `where` names it: a session by its id, a place as `place:` and its id. Nothing outside it is listed or sent; the
   core checks every path. A file is sent as what it is, except a page (HTML and the like), which comes as text so
   that it never runs with Demido's address. A text file comes with its version, and is saved only over that version
   (DECISIONS Q6). */
import { create } from 'zustand'
import { coreGet, onCoreEvent, onMissed, problemOf } from './core'
import { draftNames, draftOf, dropDraft, setDraft } from './drafts'

/** `shown_as`: how the window shows a file. */
export type ShownAs = 'markdown' | 'html' | 'text' | 'image' | 'svg' | 'pdf' | 'video' | 'audio' | 'other'
export interface FolderEntry { name: string; path: string; kind: 'folder' | 'file'; shown_as: ShownAs | null; size: number; modified: number | null; /** A link to something else in its place. */ link?: boolean }
/** A folder, or a part of one: a folder of thousands comes in parts, all of the same reading of it (`mark`). `all`: how many things
    are in it, `folders` of them folders; `size`: what its own files come to. `same`: nothing changed since the reading asked about,
    and there are no entries. */
export interface Listing { folder: string; path: string; entries: FolderEntry[]; more: number; all?: number; folders?: number; size?: number; mark?: string; same?: boolean }
export type By = 'name' | 'changed' | 'size' | 'kind'
export interface Order { by: By; down: boolean }
export interface Saved { path: string; size: number; modified: number | null; version: string }

/** Whether `where` is a place of Files rather than a session. */
export const isPlace = (where: string) => where.startsWith('place:')
/** The core's address for a session's folder or a place. */
const base = (where: string) => (isPlace(where) ? `/places/${encodeURIComponent(where.slice(6))}` : `/sessions/${encodeURIComponent(where)}`)

/** What is in a folder (`''` for itself), in the order asked for. Throws with the core's words. Without `hidden`, names that
    start with a dot are left out. `from` and `most`: which part of it; `mark`: of which reading. */
export function listFolder(session: string, path = '', hidden = false, how: Partial<Order> & { from?: number; most?: number; mark?: string } = {}): Promise<Listing> {
  const more = [hidden && 'hidden=true', how.by && how.by !== 'name' && `by=${how.by}`, how.down && 'down=true', how.from && `from=${how.from}`, how.most && `most=${how.most}`, how.mark && `mark=${encodeURIComponent(how.mark)}`].filter(Boolean)
  return coreGet<Listing>(`${base(session)}/files?path=${encodeURIComponent(path)}${more.map((m) => `&${m}`).join('')}`)
}

/** Where a file is fetched from, for an image, a video, a PDF. The window's own sign-in goes with it. */
export function fileUrl(session: string, path: string): string {
  return `/api/v1${base(session)}/files/content?path=${encodeURIComponent(path)}`
}

/** The most of a text file that is shown: a longer one is shown up to here, says so, and is not edited. */
export const MOST_TEXT = 2_000_000

/** A text file as it was read: its text (up to `MOST_TEXT` bytes), its version (`null`: it cannot be saved
    from here), the letters it is written in when they are not UTF-8, and when it last changed. */
export interface Opened { text: string; version: string | null; letters?: string; modified: number | null }
/** Why a file is only read here, for the person; `null` when it can be written in. */
export const whyRead = (it: string, o: Pick<Opened, 'version' | 'letters'>): string | null => (o.version !== null ? null
  : o.letters ? `${it} is saved in an older kind of letters (${o.letters}), so it is only read here: writing in it would lose some of them. Save it as UTF-8 in the program it comes from, and it can be written in.`
  : `${it} is too large to be written in here.`)
/** Whether two texts are the same but for how their lines end, which an editor does not say. */
export const sameText = (a: string, b: string) => a === b || a.replace(/\r\n/g, '\n') === b.replace(/\r\n/g, '\n')

/** Reads a text file. */
export async function readText(session: string, path: string, size: number): Promise<Opened> {
  const res = await fetch(fileUrl(session, path), { headers: size > MOST_TEXT ? { Range: `bytes=0-${MOST_TEXT - 1}` } : {} })
  if (!res.ok) throw await problemOf(res)
  const modified = Date.parse(res.headers.get('last-modified') ?? '')
  // One that is not in UTF-8 comes as it is, with the name of its letters.
  const said = /charset=([\w-]+)/i.exec(res.headers.get('content-type') ?? '')?.[1]?.toLowerCase(), letters = said === 'utf-8' ? undefined : said
  return { text: letters ? new TextDecoder(letters).decode(await res.arrayBuffer()) : await res.text(), letters, version: res.status === 206 ? null : res.headers.get('etag'), modified: Number.isNaN(modified) ? null : modified }
}

/** Saves a text file over `replaces`, the version it was opened at (`*`: over whatever is there). */
export async function saveText(session: string, path: string, text: string, replaces: string): Promise<Saved> {
  const res = await fetch(fileUrl(session, path), {
    method: 'PUT',
    headers: { accept: 'application/json', 'content-type': 'text/plain; charset=utf-8', 'if-match': replaces },
    body: text,
  })
  if (!res.ok) throw await problemOf(res)
  return res.json() as Promise<Saved>
}

/** What is different between a text file as it is now and `text`, the person's edit of it: a unified diff,
    `-` for lines only the file has, `+` for lines only the edit has. */
export async function compareText(session: string, path: string, text: string): Promise<{ diff: string; stat: string }> {
  const res = await fetch(`/api/v1${base(session)}/files/compare?path=${encodeURIComponent(path)}`, {
    method: 'POST',
    headers: { accept: 'application/json', 'content-type': 'text/plain; charset=utf-8' },
    body: text,
  })
  if (!res.ok) throw await problemOf(res)
  return res.json() as Promise<{ diff: string; stat: string }>
}

async function sent<T>(path: string, body: unknown): Promise<T> {
  const res = await fetch(`/api/v1${path}`, { method: 'POST', headers: { accept: 'application/json', 'content-type': 'application/json' }, body: JSON.stringify(body) })
  if (!res.ok) throw await problemOf(res)
  return res.json() as Promise<T>
}

/** A file or folder deleted in the window, kept for 30 days to be put back; `kept` is false when it was
    deleted for good. */
export interface Deleted { id: string; path: string; size: number; at: number; kind?: 'file' | 'folder'; kept?: boolean }

/** The drafts of a file, or of every file inside a folder (`''`: all of them). */
function draftsUnder(session: string, path: string): string[] {
  const own = draftKey(session, path), inside = draftKey(session, path && `${path}/`)
  return Object.keys(useDrafts.getState().drafts).filter((k) => k === own || k.startsWith(inside))
}

/** Deletes a file or a folder of the session's folder: it is kept for 30 days, to be put back; or, `forGood`,
    removed with nothing kept. Edits not saved inside it go. A 409 says it is too big to keep. */
export async function deleteFile(session: string, path: string, forGood = false): Promise<Deleted> {
  const res = await fetch(`/api/v1${base(session)}/files?path=${encodeURIComponent(path)}${forGood ? '&for_good=true' : ''}`, { method: 'DELETE', headers: { accept: 'application/json' } })
  if (!res.ok) throw await problemOf(res)
  const { put } = useDrafts.getState()
  for (const key of draftsUnder(session, path)) put(key, null)
  return res.json() as Promise<Deleted>
}

/** Whether a path is this one, or inside it when it is a folder. */
export const isUnder = (path: string, under: string) => path === under || path.startsWith(`${under}/`)

/** The files and folders deleted from the session's folder that are still kept, the most recent first. */
export function listDeleted(session: string): Promise<Deleted[]> {
  return coreGet<Deleted[]>(`${base(session)}/files/deleted`)
}

/** The same by its place: every session's folder is one too. */
const placed = (where: string) => `/places/${encodeURIComponent(isPlace(where) ? where.slice(6) : `session:${where}`)}`

/** Puts a deleted file or folder back where it was; never over one that is there now (409), unless `beside` it, with a name of
    its own. `undo`: what takes it out again. */
export function putBack(session: string, id: string, beside = false): Promise<FolderEntry & { undo?: string | null }> {
  return sent(`${placed(session)}/files/deleted/${encodeURIComponent(id)}/put-back${beside ? '?beside=true' : ''}`, {})
}

/** Makes an empty file in a place, or in a session's folder; never over one that is there (409). */
export function newFile(session: string, path: string): Promise<FolderEntry> {
  return sent(`${placed(session)}/files`, { path })
}

/** Renames a file or folder of the session's folder; never over one that is there (409). An edit not
    saved goes with the file to its new name. */
export async function renameFile(session: string, from: string, to: string): Promise<FolderEntry> {
  // A place's move keeps a vault's links leading where they did (DECISIONS I9).
  const moved = isPlace(session) ? (await sent<{ entry: FolderEntry }>(`${base(session)}/files/move`, { from, to })).entry : await sent<FolderEntry>(`${base(session)}/files/rename`, { from, to })
  const { drafts, put } = useDrafts.getState()
  const prefix = draftKey(session, from)
  for (const key of draftsUnder(session, from)) {
    put(draftKey(session, moved.path) + key.slice(prefix.length), drafts[key])
    put(key, null)
  }
  return moved
}

/** Which edits were made since the page was opened. */
const typedHere = new Set<string>()

/** An edit not saved yet: the text, and the version of the file it was made to. */
export interface Draft { text: string; version: string; /** Of a note, which is saved as it is written: nobody has to ask for it. */ asWritten?: boolean }

/** Edits not saved yet: moving to another file loses none of them, nor does a page that closes without asking (a
    phone's, a crash). */
const KEPT = 'file/'
export const useDrafts = create<{ drafts: Record<string, Draft>; put: (key: string, draft: Draft | null) => void }>((set) => ({
  drafts: Object.fromEntries(draftNames(KEPT).map((n) => [n.slice(KEPT.length), draftOf<Draft | null>(n, null)!])),
  put: (key, draft) => {
    if (draft) { setDraft<Draft | null>(KEPT + key, null, draft); typedHere.add(key) } else { dropDraft(KEPT + key); typedHere.delete(key) }
    set((s) => {
      const drafts = { ...s.drafts }
      if (draft) drafts[key] = draft
      else delete drafts[key]
      return { drafts }
    })
  },
}))

/** A session was deleted: the edits of its files, and of those made in it, go with it. */
export function dropDraftsOf(session: string) {
  const { put } = useDrafts.getState()
  for (const key of draftsUnder(session, '')) put(key, null)
  for (const name of draftNames(`artifact/${session}/`)) dropDraft(name)
}

/** Which file a draft belongs to. */
export const draftKey = (session: string, path: string) => `${session}\u0000${path}`

/** How often each session's folder may have changed since the window opened. What is shown of a folder
    looks again when its count moves. */
export const useFolderTicks = create<{ ticks: Record<string, number>; all: number; bump: (session: string) => void }>((set) => ({
  ticks: {},
  all: 0,
  bump: (session) => set((s) => ({ ticks: { ...s.ticks, [session]: (s.ticks[session] ?? 0) + 1 } })),
}))
/** The count for one folder: it moves when that folder may have changed, and when news of any was missed. */
export const useFolderTick = (where: string) => useFolderTicks((s) => (s.ticks[where] ?? 0) + s.all)

let watching = false
/** Hears what can change a session's folder: a tool the model used, a turn's end (a program such as Claude
    Code works in the folder too), a turn undone, a file saved; and what changes in a place, as the core sees it on
    disk (`place.changed`). Started by the Files screen, once. */
export function watchFolders() {
  if (watching) return
  watching = true
  for (const kind of ['tool.used', 'message.done', 'message.failed', 'message.stopped', 'change.undone', 'session.file_saved', 'session.artifact_kept']) {
    onCoreEvent(kind, (e) => { if (e.subject) useFolderTicks.getState().bump(e.subject) })
  }
  onCoreEvent('place.changed', (e) => { if (e.subject) useFolderTicks.getState().bump(`place:${e.subject}`) })
  onMissed(() => useFolderTicks.setState((s) => ({ all: s.all + 1 })))
}

// Closing the window, or going to another address, with an edit made in it and not saved: the browser asks first.
if (typeof window !== 'undefined') {
  window.addEventListener('beforeunload', (e) => {
    if (typedHere.size) e.preventDefault()
  })
}
