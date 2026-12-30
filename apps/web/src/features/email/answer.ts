/* Writing back: what a new message, a reply, a forward and a kept draft begin with. The writing itself is compose.tsx. */
import { useState } from 'react'
import { coreGet } from '@/data/core'
import { known } from '@/data/read'
import { toast } from '@/data/toasts'
import { asBase64, type Composing } from './compose'
import { openKey, type KeptHere, type Mailbox } from './mailbox'
import { fileUrl, messagePath, ownOf, passedOn, people, quote, re, signed, type At, type Opened, type Summary } from './words'
import { startWriting } from './writing'

const NOBODY: ReadonlySet<string> = new Set()
const thread = (m: Opened) => ({ in_reply_to: m.message_id, references: m.message_id ? [...m.references.filter((r) => r !== m.message_id), m.message_id] : m.references })

/** A message whole: from what is open already, or read now (a reply from the list, before it was opened). */
const whole = (m: At) => { const had = known<Opened>(openKey(m)); return had ? Promise.resolve(had) : coreGet<Opened>(messagePath(m)) }

/** The message that is answered or passed on, for the core to mark it so once the answer went. */
const answers = (m: Opened, how: 'reply' | 'forward') => ({ account: m.account, folder: m.folder, uid: m.uid, validity: m.validity ?? null, how })

export interface Answers {
  write: (patch: Partial<Composing>) => void
  reply: (m: Summary, everyone: boolean) => Promise<void>
  forward: (m: Summary) => Promise<void>
  resume: (d: KeptHere) => void
  /** The files of the message being forwarded are on their way. */
  forwarding: boolean
}

/** Goes on with a draft, with the files kept with it: they are fetched once it is open. */
export const resume = (d: KeptHere) => startWriting({
  draft: d.id, mode: d.answers?.how === 'forward' ? 'forward' : d.in_reply_to ? 'reply' : 'new', account: d.account, from: d.from || undefined, to: d.to, cc: d.cc, bcc: d.bcc, subject: d.subject, text: d.text,
  in_reply_to: d.in_reply_to, references: d.references, files: [], named: d.kept_files?.map((f) => f.name) ?? [], answers: d.answers ?? null,
})

export function useAnswers(box: Mailbox): Answers {
  const [forwarding, setForwarding] = useState(false)
  const write = (patch: Partial<Composing>) => {
    const account = patch.account ?? box.one?.id ?? box.accounts[0]!.id
    startWriting({ draft: null, mode: 'new', account, to: '', cc: '', bcc: '', subject: '', in_reply_to: null, references: [], files: [], answers: null, ...patch, text: signed(patch.text ?? '', '', box.accountOf(account)?.signature ?? '') })
  }
  /** A reply goes where the message asks answers to go (Reply-To, DECISIONS Y17), else to its sender; to everyone, the
   *  others it went to are in Cc, as mail programs do. Never the person: an answer to what they sent themselves goes to
   *  those they sent it to. */
  const reply = async (listed: Summary, everyone: boolean) => {
    let m: Opened
    try { m = await whole(listed) } catch (e) { toast(`Not opened, so not answered. ${(e as Error).message}`, undefined, 'task-failed'); return }
    const of = box.accountOf(m.account), mine = of ? ownOf(of) : NOBODY
    // Written to another address of the person's: the answer comes from there, and does not give the main one away.
    const at = [m.to, m.cc].flatMap(people).map((p) => p.address.toLowerCase())
    const from = of && !at.includes(of.address.toLowerCase()) ? of.also?.find((a) => at.includes(a)) : undefined
    const unique = (lines: string[], not: string[]) => [...new Map(lines.flatMap(people).map((p) => p.address).filter((a) => a.includes('@') && !/\s/.test(a) && !mine.has(a.toLowerCase()) && !not.includes(a.toLowerCase())).map((a) => [a.toLowerCase(), a])).values()]
    const asked = unique([m.reply_to?.trim() ? m.reply_to : m.from], [])
    const to = asked.length ? asked : unique([m.to], [])
    const cc = everyone ? unique([m.from, m.to, m.cc], to.map((a) => a.toLowerCase())) : []
    write({ mode: everyone ? 'replyAll' : 'reply', account: m.account, from, to: to.join(', '), cc: cc.join(', '), subject: re(m.subject, 'Re'), text: quote(m), answers: answers(m, 'reply'), ...thread(m) })
  }
  const forward = async (listed: Summary) => {
    setForwarding(true)
    let m: Opened | null = null
    try {
      m = await whole(listed)
      const at = m
      const files = await Promise.all(m.files.map(async (name, n) => {
        const res = await fetch(fileUrl(at, n))
        if (!res.ok) throw new Error(`${name} could not be fetched (${res.status}).`)
        const blob = await res.blob()
        return { name, content_type: blob.type || null, base64: await asBase64(blob), size: blob.size }
      }))
      write({ mode: 'forward', account: m.account, subject: re(m.subject, 'Fwd'), text: passedOn(m), files, answers: answers(m, 'forward') })
    } catch (e) {
      toast(m ? `Forwarded without its files. ${(e as Error).message}` : `Not opened, so not forwarded. ${(e as Error).message}`, undefined, 'task-failed')
      if (m) write({ mode: 'forward', account: m.account, subject: re(m.subject, 'Fwd'), text: passedOn(m), answers: answers(m, 'forward') })
    }
    setForwarding(false)
  }
  return { write, reply, forward, resume, forwarding }
}
