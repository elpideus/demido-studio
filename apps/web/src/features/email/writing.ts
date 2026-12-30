/* The message being written, kept until it is sent, thrown away or put with the drafts.

   There is one at a time, in the window over the corner, and nothing takes its place without its words being kept
   first: it is put with the drafts, and stays in this browser until the core has it. Its files are too large for this
   browser's storage: they are kept with its draft as soon as they are attached, and had back from there after the page was
   read again. */
import { create } from 'zustand'
import { draftNames, draftOf, dropDraft, setDraft, useDraft } from '@/data/drafts'
import { freshId } from '@/data/ids'
import { refresh } from '@/data/read'
import { toast } from '@/data/toasts'
import { forgetDraft, keepDraft, type Composing, type Picked } from './compose'
import { closed } from './words'

/** A message being written, without its files: only their names. */
export type Written = Omit<Composing, 'files' | 'named'> & { key: string; named: string[]; small: boolean; /** Whether the person changed it since it was opened. */ touched: boolean; /** The text it began with: a signature, what is quoted. */ begun?: string }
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
  keepSoon(key)
  return true
}
/** Files that were kept with its draft are here again. */
export function filesBack(key: string, files: Picked[]) {
  if (writtenNow()?.key === key) useFiles.setState((s) => ({ [key]: [...files.filter((f) => !s[key]?.some((x) => x.name === f.name)), ...(s[key] ?? NO_FILES)] }))
}
/** Its files as they are to be kept: `null`, those kept already, where some are not here (yet). */
const filesFor = (c: Written) => { const files = useFiles.getState()[c.key] ?? NO_FILES; return c.named.some((n) => !files.some((f) => f.name === n)) ? null : files }

const soon = new Map<string, ReturnType<typeof setTimeout>>()
/** Keeps it with the drafts while it is being written, once files were attached or taken off: this browser cannot hold them. */
function keepSoon(key: string) {
  clearTimeout(soon.get(key))
  soon.set(key, setTimeout(() => {
    soon.delete(key)
    const c = writtenNow()
    if (c?.key !== key || useSending.getState().key === key) return
    const draft = c.draft ?? c.key
    inTurn(key, async () => {
      // Without it the files are held by this page alone, as is said once they are missed.
      const kept = await keepDraft({ ...c, draft }, filesFor(c)).catch(() => null)
      if (!kept) return
      if (writtenNow()?.key === key) changeWritten(key, (w) => ({ draft, touched: w.touched }))
      draftsChanged(c.account)
    })
  }, 800))
}
/** Ends once nothing of this message is on its way to the drafts. */
export const settled = (key: string): Promise<void> => { clearTimeout(soon.get(key)); soon.delete(key); return keeping.get(key) ?? Promise.resolve() }

/** Takes the message off the screen, for good: it was sent, thrown away, or is kept elsewhere. */
export function endWritten(key: string) {
  if (writtenNow()?.key === key) dropDraft(MAIL)
  // One that is on its way to the drafts has its files until it is there.
  if (!draftOf<Written | null>(ASIDE + key, none)) setFiles(key, NO_FILES)
}

const hasWords = (c: Written) => Boolean(c.to.trim() || c.cc.trim() || c.bcc.trim() || c.subject.trim() || (c.text.trim() && c.text.trim() !== (c.draft ? '' : c.begun?.trim())))
const asides = () => draftNames(ASIDE).flatMap((n) => draftOf<Written | null>(n, none) ?? [])

const keeping = new Map<string, Promise<void>>()
/** Closed, opened and closed again: the later words are kept after the earlier ones, never before. */
function inTurn(key: string, what: () => Promise<void>) {
  const after = (keeping.get(key) ?? Promise.resolve()).then(what)
  keeping.set(key, after)
  void after.then(() => { if (keeping.get(key) === after) keeping.delete(key) })
}
/** Puts a message with the drafts. Until the core has it, it stays in this browser. */
function putAside(was: Written, quietly = false) {
  clearTimeout(soon.get(was.key))
  // Its own key names a new draft, so that keeping it twice (the page read again halfway) makes one draft, not two.
  const c: Written = { ...was, draft: was.draft ?? was.key }
  setDraft<Written | null>(ASIDE + c.key, none, c)
  const files = filesFor(c)
  inTurn(c.key, () => keep(c, files, quietly))
}
async function keep(c: Written, files: Picked[] | null, quietly: boolean) {
  try {
    const kept = await keepDraft(c, files)
    if (draftOf<Written | null>(ASIDE + c.key, none) === c) dropDraft(ASIDE + c.key)
    if (writtenNow()?.key !== c.key) setFiles(c.key, NO_FILES)
    draftsChanged(c.account)
    if (quietly) return
    const without = c.named.filter((n) => !kept.kept_files?.some((f) => f.name === n))
    const where = kept.on_server ? 'Kept as a draft, here and in the server’s Drafts folder.' : 'Kept as a draft.'
    toast(without.length ? `${where} Without ${without.join(', ')}: attach ${without.length === 1 ? 'it' : 'them'} again when you send it.` : where)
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
  const { files, named, ...rest } = c
  const key = freshId()
  if (files.length) useFiles.setState({ [key]: files })
  setDraft<Written | null>(MAIL, none, { ...rest, to: closed(c.to), cc: closed(c.cc), bcc: closed(c.bcc), key, named: named ?? files.map((f) => f.name), small: false, touched: false, begun: c.text })
}

/** Closes the message: kept as a draft, or let go of when there is nothing in it. */
export function closeWritten(key: string) {
  const c = writtenNow()
  if (c?.key !== key || useSending.getState().key === key) return
  // One that was only looked at is as it was.
  if (c.touched && (hasWords(c) || c.named.length)) putAside(c)
  else if (c.touched) forget(c, () => {})
  endWritten(key)
}
/** Its draft goes, also one that is only on its way there. */
function forget(c: Written, wrong: (e: Error) => void) {
  const was = keeping.has(c.key) || c.draft
  void settled(c.key).then(() => (was ? forgetDraft(c.account, c.draft ?? c.key).then(() => draftsChanged(c.account), (e: Error) => { if (c.draft) wrong(e) }) : undefined))
}

/** Throws the message away, and the draft it was. */
export function throwAway(key: string) {
  const c = writtenNow()
  if (c?.key !== key || useSending.getState().key === key) return
  forget(c, (e) => toast(`Its draft was not deleted. ${e.message}`, undefined, 'task-failed'))
  endWritten(key)
}
