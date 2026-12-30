/* What is written to a chat and not sent yet.

   Everything here is kept under the place it is for: an account, a chat in it, a topic of that chat. A send takes its
   words out of the box as it starts, so that a second press finds none; from then on it is a message on its way, shown
   in the chat it was written in, wherever the person is by then (outbox.ts). */
import { create } from 'zustand'
import { draftOf, dropDraft, setDraft } from '@/data/drafts'
import { freshId } from '@/data/ids'
import { api } from './carried'
import type { Line } from './chat'
import type { Pending } from './files'
import { NO_PICKS, unwire, wire, type Pick, type Wire } from './marks'

export interface Place { account: string; chat: string; topic: string | null; /** The post, for a comment under it. */ post?: string }
const enc = encodeURIComponent
/** The name a place's words are kept under (data/drafts.ts), and the message being answered there. */
export const wordsOf = (p: Place) => (p.post ? `comment/${p.account}/${p.chat}/${p.post}` : `chat/${p.account}/${p.chat}/${p.topic ?? ''}`)
export const replyOf = (p: Place) => (p.post ? `comment-reply/${p.account}/${p.chat}/${p.post}` : `reply/${p.account}/${p.chat}/${p.topic ?? ''}`)
export const editOf = (p: Place, line: string) => `edit/${p.account}/${p.chat}/${line}`
/** Who is named in the words kept under a name (marks.ts). */
export const picksOf = (words: string) => `named/${words}`

/** What of an account's chats is read is kept under these names (data/read.ts). */
export const listKey = (account: string) => `linked/${account}/list`
export const inChat = (account: string, chat: string) => `linked/${account}/in/${chat}/`
export const linesKey = (p: Place) => (p.post ? `${inChat(p.account, p.chat)}comments/${p.post}` : `${inChat(p.account, p.chat)}lines/${p.topic ?? ''}`)
export const storiesKey = (account: string) => `linked/${account}/stories`

/** The files waiting to be sent, by place. Not kept when the page is read again: a page may not open a file by itself. */
export const useWaiting = create<Record<string, Pending[]>>(() => ({}))
export const NO_FILES: Pending[] = []
export function changeWaiting(name: string, how: (was: Pending[]) => Pending[]) {
  useWaiting.setState((s) => ({ [name]: how(s[name] ?? NO_FILES) }))
}

export async function upload(account: string, file: File): Promise<string> {
  const res = await fetch(api(`/linked/${enc(account)}/uploads`), { method: 'POST', body: file, headers: { 'content-type': 'application/octet-stream' } })
  const answer = await res.json().catch(() => null)
  if (!res.ok) throw new Error(answer?.error?.message ?? `The core answered ${res.status}.`)
  return answer.upload as string
}
/** What the core is told of a file, beside its upload. */
export const facts = (p: Pending) => ({ kind: p.kind, name: p.file.name, mime: p.file.type || undefined, seconds: p.seconds, width: p.width, height: p.height, thumb: p.thumb, waveform: p.waveform })

/** What is in a place's box this moment, as its service takes it. */
export const written = (service: string, place: Place): Wire & { said: string; picks: Pick[] } => {
  const said = draftOf(wordsOf(place), ''), picks = draftOf(picksOf(wordsOf(place)), NO_PICKS)
  return { ...wire(service, said, picks), said, picks }
}

const asBefore = new WeakMap<Line, { text: string; picks: Pick[] }>()
/** A sent message as its box has it before anything of it is changed. The same for as long as the message is. */
export function before(service: string, line: Line, name: (id: string) => string | null | undefined): { text: string; picks: Pick[] } {
  let it = asBefore.get(line)
  if (!it) asBefore.set(line, (it = unwire(service, line.text, line.extra, name)))
  return it
}

/** Takes what is in a place's box out of it, to be sent. */
export function takeOut(place: Place) {
  dropDraft(wordsOf(place))
  dropDraft(picksOf(wordsOf(place)))
  dropDraft(replyOf(place))
  changeWaiting(wordsOf(place), () => NO_FILES)
}

/** The key of what is sent from a box that stays open until it went (a scheduled message, an answer to a story): the
    same one for as long as it is the same thing, so that pressing twice sends once, also after the page was read again. */
export function keyFor(name: string, what: unknown): string {
  const said = JSON.stringify(what)
  const was = draftOf<{ key: string; said: string } | null>(`key/${name}`, null)
  if (was?.said === said) return was.key
  const key = freshId()
  setDraft<{ key: string; said: string } | null>(`key/${name}`, null, { key, said })
  return key
}
/** It went: the same words again are another message. */
export const keyUsed = (name: string) => dropDraft(`key/${name}`)
