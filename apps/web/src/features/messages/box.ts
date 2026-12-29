/* What is written to a chat and not sent yet, and how it is sent.

   Everything here is kept under the place it is for: an account, a chat in it, a topic of that chat. A send takes its
   words out of the box as it starts, so that a second press finds none, and goes to the place it was written in,
   wherever the person is by then. What could not be sent goes back to that same place, in the order it was written. */
import { create } from 'zustand'
import { coreSend } from '@/data/core'
import { back, dropDraft, setDraft } from '@/data/drafts'
import { toast } from '@/data/store'
import { api } from './carried'
import type { Line } from './conversation'
import type { Pending } from './files'

export interface Place { account: string; chat: string; topic: string | null }
const enc = encodeURIComponent
const chatUrl = (p: Place) => `/linked/${enc(p.account)}/chats/${enc(p.chat)}`
/** The name a place's words are kept under (data/drafts.ts), and the message being answered there. */
export const wordsOf = (p: Place) => `chat/${p.account}/${p.chat}/${p.topic ?? ''}`
export const replyOf = (p: Place) => `reply/${p.account}/${p.chat}/${p.topic ?? ''}`
export const editOf = (p: Place, line: string) => `edit/${p.account}/${p.chat}/${line}`

/** The files waiting to be sent, by place. Not kept when the page is read again: a page may not open a file by itself. */
export const useWaiting = create<Record<string, Pending[]>>(() => ({}))
export const NO_FILES: Pending[] = []
export function changeWaiting(name: string, how: (was: Pending[]) => Pending[]) {
  useWaiting.setState((s) => ({ [name]: how(s[name] ?? NO_FILES) }))
}

/** The places something is being sent to right now. */
export const useSending = create<Record<string, boolean>>(() => ({}))

interface Job {
  text: string
  reply: Line | null
  files: Pending[]
  silent: boolean
  /** Whether it came from the box, and goes back there if it is not sent. A bot's button does not. */
  written: boolean
  sent: () => void
}
const queues = new Map<string, Job[]>()

export async function upload(account: string, file: File): Promise<string> {
  const res = await fetch(api(`/linked/${enc(account)}/uploads`), { method: 'POST', body: file, headers: { 'content-type': 'application/octet-stream' } })
  const answer = await res.json().catch(() => null)
  if (!res.ok) throw new Error(answer?.error?.message ?? `The core answered ${res.status}.`)
  return answer.upload as string
}
export const asSent = async (account: string, p: Pending) => ({ upload: await upload(account, p.file), kind: p.kind, name: p.file.name, mime: p.file.type || undefined, seconds: p.seconds, width: p.width, height: p.height, thumb: p.thumb, waveform: p.waveform })

/** Each file is a message of its own; the words go with the first that can carry them, or else after. What has gone is
    taken off the job as it goes, so that what is left is what was not sent. */
async function deliver(place: Place, job: Job) {
  const say = async (what: Record<string, unknown>) => {
    await coreSend('POST', `${chatUrl(place)}/send`, { ...what, quote: job.reply?.id, silent: job.silent, topic: place.topic ?? undefined })
    job.reply = null
  }
  while (job.files.length) {
    const file = job.files[0]
    const caption = file.kind === 'voice' ? '' : job.text
    await say({ text: caption, file: await asSent(place.account, file) })
    if (caption) job.text = ''
    job.files = job.files.slice(1)
    if (file.preview) URL.revokeObjectURL(file.preview)
  }
  if (job.text.trim()) await say({ text: job.text })
}

async function run(place: Place, jobs: Job[]) {
  const name = wordsOf(place)
  useSending.setState({ [name]: true })
  while (jobs.length) {
    try {
      await deliver(place, jobs[0])
      jobs.shift()!.sent()
    } catch (e) {
      // What was written after it waits too: sent now, it would come before what it follows.
      const unsent = jobs.splice(0).filter((j) => j.written)
      const words = unsent.map((j) => j.text).filter((t) => t.trim()).join('\n\n')
      if (words) setDraft(name, '', (since) => back(words, since))
      const files = unsent.flatMap((j) => j.files)
      if (files.length) changeWaiting(name, (since) => [...files, ...since])
      const reply = unsent.find((j) => j.reply)?.reply
      if (reply) setDraft<Line | null>(replyOf(place), null, (now) => now ?? reply)
      toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  queues.delete(name)
  useSending.setState({ [name]: false })
}

// The page goes while something still waits its turn: those words were never asked for, so they are back in their box
// when it is read again. (What is on its way may have arrived, and is not offered a second time.) Before the drafts are
// written, which happens on the same news.
if (typeof window !== 'undefined') window.addEventListener('pagehide', (e) => {
  if (e.persisted) return
  for (const [name, jobs] of queues) {
    const words = jobs.slice(1).filter((j) => j.written && j.text.trim()).map((j) => j.text).join('\n\n')
    if (words) setDraft(name, '', (since) => back(words, since))
  }
}, { capture: true })

/** Sends to a place, after what is already on its way there. */
export function sendTo(place: Place, job: Job) {
  const name = wordsOf(place)
  const jobs = queues.get(name)
  if (jobs) { jobs.push(job); return }
  const first = [job]
  queues.set(name, first)
  void run(place, first)
}

/** Takes what is in a place's box out of it, to be sent. */
export function takeOut(place: Place) {
  dropDraft(wordsOf(place))
  dropDraft(replyOf(place))
  changeWaiting(wordsOf(place), () => NO_FILES)
}
