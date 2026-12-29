/* The message being written, kept until it is sent, thrown away or put with the drafts.

   There is one at a time, in the window over the corner, and nothing takes its place without its words being kept
   first: it is put with the drafts, and stays in this browser until the core has it. Its files are too large for this
   browser's storage, so they are held only while the page is open; their names are kept, to say which are missing. */
import { create } from 'zustand'
import { draftNames, draftOf, dropDraft, setDraft, useDraft } from '@/data/drafts'
import { freshId } from '@/data/ids'
import { refresh } from '@/data/read'
import { toast } from '@/data/toasts'
import { forgetDraft, keepDraft, type Composing, type Picked } from './compose'

/** A message being written, without its files: only their names. */
export type Written = Omit<Composing, 'files'> & { key: string; named: string[]; small: boolean; /** Whether the person changed it since it was opened. */ touched: boolean }
const MAIL = 'mail'
const ASIDE = 'mail-aside/'
const none: Written | null = null
/** In the place of an account: every account at once. */
export const ALL = 'all'
export const draftsKey = (account: string) => `email/${account}/drafts`
/** An account's drafts changed: they are shown with it, and with those of every account. */
export const draftsChanged = (account: string) => { refresh(draftsKey(account)); refresh(draftsKey(ALL)) }

export const useFiles = create<Record<string, Picked[]>>(() => ({}))
export const NO_FILES: Picked[] = []
/** The message that is being sent right now, by its key. */
export const useSending = create<{ key: string | null }>(() => ({ key: null }))

export const useWritten = () => useDraft<Written | null>(MAIL, none)[0]
export const writtenNow = () => draftOf<Written | null>(MAIL, none)
const setFiles = (key: string, files: Picked[]) => useFiles.setState(files.length ? { [key]: files } : (({ [key]: _, ...rest }) => rest)(useFiles.getState()), true)

/** Changes the message with this key as it is by now, so that what comes late (a file read, a model's words) changes its
    own part and nothing typed since. `false`: that message is not being written any more. */
export function changeWritten(key: string, how: (was: Written) => Partial<Written>): boolean {
  const was = writtenNow()
  if (was?.key !== key) return false
  setDraft<Written | null>(MAIL, none, { ...was, touched: true, ...how(was) })
  return true
}
export function changeFiles(key: string, how: (was: Picked[]) => Picked[]): boolean {
  const files = how(useFiles.getState()[key] ?? NO_FILES)
  if (!changeWritten(key, () => ({ named: files.map((f) => f.name) }))) return false
  useFiles.setState({ [key]: files })
  return true
}

/** Takes the message off the screen, for good: it was sent, thrown away, or is kept elsewhere. */
export function endWritten(key: string) {
  if (writtenNow()?.key === key) dropDraft(MAIL)
  setFiles(key, NO_FILES)
}

const hasWords = (c: Written) => Boolean(c.to.trim() || c.subject.trim() || c.text.trim())
const asides = () => draftNames(ASIDE).flatMap((n) => draftOf<Written | null>(n, none) ?? [])

const keeping = new Map<string, Promise<void>>()
/** Puts a message with the drafts. Until the core has it, it stays in this browser. */
function putAside(was: Written, quietly = false) {
  // Its own key names a new draft, so that keeping it twice (the page read again halfway) makes one draft, not two.
  const c: Written = { ...was, draft: was.draft ?? was.key }
  setDraft<Written | null>(ASIDE + c.key, none, c)
  // Closed, opened and closed again: the later words are kept after the earlier ones, never before.
  const after = (keeping.get(c.key) ?? Promise.resolve()).then(() => keep(c, quietly))
  keeping.set(c.key, after)
  void after.then(() => { if (keeping.get(c.key) === after) keeping.delete(c.key) })
}
async function keep(c: Written, quietly: boolean) {
  try {
    const kept = await keepDraft(c)
    if (draftOf<Written | null>(ASIDE + c.key, none) === c) dropDraft(ASIDE + c.key)
    draftsChanged(c.account)
    if (quietly) return
    const where = kept.on_server ? 'Kept as a draft, here and in the server’s Drafts folder.' : 'Kept as a draft.'
    toast(c.named.length ? `${where} Its files are not kept with it: attach them again when you send it.` : where)
  } catch (e) {
    if (!quietly) toast(`Not kept as a draft yet. ${(e as Error).message} The text is safe in this browser.`, { label: 'Open it', run: () => open(c) }, 'task-failed')
  }
}
/** What could not be put with the drafts before is tried again. */
export const keepTheRest = () => { for (const c of asides()) if (c.key !== writtenNow()?.key) putAside(c, true) }

function open(c: Written) {
  if (!makeRoom()) return
  dropDraft(ASIDE + c.key)
  setDraft<Written | null>(MAIL, none, { ...c, small: false })
}

/** Makes room for another message: the one there is put with the drafts if the person wrote anything in it. */
function makeRoom(): boolean {
  const was = writtenNow()
  if (!was) return true
  if (useSending.getState().key === was.key) { toast('Your message is still being sent. Try again in a moment.'); return false }
  if (was.touched && (hasWords(was) || was.named.length)) putAside(was)
  endWritten(was.key)
  return true
}

/** Opens a message to write in. */
export function startWriting(c: Composing) {
  const was = writtenNow()
  // The draft that is open already is only brought back up: what the list has of it is older.
  if (c.draft && was?.draft === c.draft) { changeWritten(was.key, (w) => ({ small: false, touched: w.touched })); return }
  const newer = c.draft ? asides().find((a) => a.draft === c.draft) : undefined
  if (newer) { open(newer); return }
  if (!makeRoom()) return
  const { files, ...rest } = c
  const key = freshId()
  if (files.length) useFiles.setState({ [key]: files })
  setDraft<Written | null>(MAIL, none, { ...rest, key, named: files.map((f) => f.name), small: false, touched: false })
}

/** Closes the message: kept as a draft, or let go of when there is nothing in it. */
export function closeWritten(key: string) {
  const c = writtenNow()
  if (c?.key !== key || useSending.getState().key === key) return
  if (hasWords(c) || c.named.length) putAside(c)
  else if (c.draft) void forgetDraft(c.account, c.draft).then(() => draftsChanged(c.account), () => {})
  endWritten(key)
}

/** Throws the message away, and the draft it was. */
export function throwAway(key: string) {
  const c = writtenNow()
  if (c?.key !== key || useSending.getState().key === key) return
  if (c.draft) void forgetDraft(c.account, c.draft).then(() => draftsChanged(c.account), (e: Error) => toast(`Its draft was not deleted. ${e.message}`, undefined, 'task-failed'))
  endWritten(key)
}
