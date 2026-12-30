/* What becomes of a mail after Send (DECISIONS Y22, Y28). The core has it from then on: it waits a few seconds, in which it
   can be had back, or until its time; it goes with this window closed, too. Those that wait, and those that did not go, are
   in the Outbox (outbox.tsx). */
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { refresh } from '@/data/read'
import { dismissToast, toast } from '@/data/toasts'
import { moment } from '@/ui/format'
import { namesOf } from './words'
import type { KeptDraft, Picked } from './compose'

export interface OutMail {
  id: string; account: string; /** The address it goes from, where that is not the account's own. */ from?: string
  to: string; cc: string; bcc: string; subject: string; text: string; files: string[]
  /** `unknown`: the server had it, and its answer never came. `held`: its time passed long ago, while Demido was closed. */
  state: 'waiting' | 'sending' | 'sent' | 'unknown' | 'failed' | 'held'
  due_at: number; /** The person set the time. */ later: boolean; made_at: number; tries: number; problem: string | null; looked: boolean
}
/** Those that need the person: they did not go, or it is not known whether they did. */
export const needsYou = (m: OutMail) => m.state === 'failed' || m.state === 'held' || m.state === 'unknown'

export const OUTBOX = '/email/outbox'
const one = (id: string) => `${OUTBOX}/${encodeURIComponent(id)}`
export const readOutbox = () => coreGet<OutMail[]>(OUTBOX)
const wentWrong = (what: string) => (e: Error) => { toast(`${what} ${e.message}`, undefined, 'task-failed'); refresh(OUTBOX) }

/** The files kept with a draft, whole. */
export const filesOf = (account: string, draft: string) =>
  coreGet<{ name: string; content_type: string | null; base64: string }[]>(`/email/accounts/${encodeURIComponent(account)}/drafts/${encodeURIComponent(draft)}/files`)
    .then((all) => all.map((f): Picked => ({ ...f, size: Math.floor((f.base64.length * 3) / 4) - (f.base64.endsWith('==') ? 2 : f.base64.endsWith('=') ? 1 : 0) })))

/** What is done with one in the Outbox. Each ends with the list as it then is. */
export const sendOut = (m: Pick<OutMail, 'id'>, at: number | null = null) => coreSend<OutMail>('POST', `${one(m.id)}/send`, { at }).then((out) => { refresh(OUTBOX); return out }, wentWrong('Not sent.'))
export const itWent = (m: OutMail) => coreSend('POST', `${one(m.id)}/went`).then(() => { refresh(OUTBOX); refresh(`email/${m.account}/`) }, wentWrong('Not changed.'))
/** Had back: a draft again, to be written on. */
export const takeBack = (m: Pick<OutMail, 'id' | 'account'>): Promise<(KeptDraft & { account: string }) | void> =>
  coreSend<KeptDraft>('POST', `${one(m.id)}/back`).then((d) => { refresh(OUTBOX); refresh(`email/${m.account}/drafts`); refresh('email/all/drafts'); return { ...d, account: m.account } }, wentWrong('It could not be had back.'))

/** Says that a mail was taken, with the way to have it back for as long as there is one. */
export function saySent(out: OutMail, resume: (d: KeptDraft & { account: string }) => void) {
  const to = namesOf([out.to, out.cc, out.bcc].filter((l) => l.trim()).join(', '))
  const undo = { label: 'Undo', run: () => void takeBack(out).then((d) => d && resume(d)) }
  if (out.later) { toast(`Goes to ${to} ${moment(out.due_at, true)}.`, undo, 'task-done'); return }
  const left = Math.max(0, out.due_at - Date.now())
  // The notice says "Undo" for exactly as long as that can be done, and what became of it once that is known.
  const said = toast(`Sending to ${to}…`, left > 1000 ? undo : undefined, 'task-running', undefined, undefined, Math.max(left, 4000))
  const off = onCoreEvent('email.sent', (e) => {
    if (e.data.id !== out.id) return
    done()
    dismissToast(said)
    toast(`Sent to ${to}.`, undefined, 'task-done')
  })
  // One that does not go is told by the core's own notices.
  const stop = setTimeout(() => done(), left + 120_000)
  const done = () => { off(); clearTimeout(stop) }
}
