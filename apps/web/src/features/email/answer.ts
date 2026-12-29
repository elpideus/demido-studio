/* Writing back: what a new message, a reply, a forward and a kept draft begin with. The writing itself is compose.tsx. */
import { useState } from 'react'
import { coreGet } from '@/data/core'
import { known } from '@/data/read'
import { toast } from '@/data/toasts'
import { asBase64, type Composing } from './compose'
import { openKey, type KeptHere, type Mailbox } from './mailbox'
import { base, fileUrl, inFolder, passedOn, people, quote, re, type At, type Opened, type Summary } from './words'
import { startWriting } from './writing'

const thread = (m: Opened) => ({ in_reply_to: m.message_id, references: m.message_id ? [...m.references.filter((r) => r !== m.message_id), m.message_id] : m.references })

/** A message whole: from what is open already, or read now (a reply from the list, before it was opened). */
const whole = (m: At) => { const had = known<Opened>(openKey(m)); return had ? Promise.resolve(had) : coreGet<Opened>(`${base(m.account)}/messages/${m.uid}${inFolder(m.folder)}`) }

export interface Answers {
  write: (patch: Partial<Composing>) => void
  reply: (m: Summary, everyone: boolean) => Promise<void>
  forward: (m: Summary) => Promise<void>
  resume: (d: KeptHere) => void
  /** The files of the message being forwarded are on their way. */
  forwarding: boolean
}

export function useAnswers(box: Mailbox): Answers {
  const [forwarding, setForwarding] = useState(false)
  const write = (patch: Partial<Composing>) =>
    startWriting({ draft: null, mode: 'new', account: box.one?.id ?? box.accounts[0]!.id, to: '', cc: '', bcc: '', subject: '', text: '', in_reply_to: null, references: [], files: [], about: null, ...patch })
  /** A reply goes where the message asks answers to go (Reply-To, DECISIONS Y17), else to its sender; to everyone, the
   *  others it went to are in Cc, as mail programs do. Never the person: an answer to what they sent themselves goes to
   *  those they sent it to. */
  const reply = async (listed: Summary, everyone: boolean) => {
    let m: Opened
    try { m = await whole(listed) } catch (e) { toast(`Not opened, so not answered. ${(e as Error).message}`, undefined, 'task-failed'); return }
    const mine = box.accountOf(m.account)?.address.toLowerCase()
    const unique = (lines: string[], not: string[]) => [...new Map(lines.flatMap(people).map((p) => p.address).filter((a) => a.includes('@') && !/\s/.test(a) && a.toLowerCase() !== mine && !not.includes(a.toLowerCase())).map((a) => [a.toLowerCase(), a])).values()]
    const asked = unique([m.reply_to?.trim() ? m.reply_to : m.from], [])
    const to = asked.length ? asked : unique([m.to], [])
    const cc = everyone ? unique([m.from, m.to, m.cc], to.map((a) => a.toLowerCase())) : []
    write({ mode: everyone ? 'replyAll' : 'reply', account: m.account, to: to.join(', '), cc: cc.join(', '), subject: re(m.subject, 'Re'), text: quote(m), about: { account: m.account, folder: m.folder, uid: m.uid }, ...thread(m) })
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
      write({ mode: 'forward', account: m.account, subject: re(m.subject, 'Fwd'), text: passedOn(m), files })
    } catch (e) {
      toast(m ? `Forwarded without its files. ${(e as Error).message}` : `Not opened, so not forwarded. ${(e as Error).message}`, undefined, 'task-failed')
      if (m) write({ mode: 'forward', account: m.account, subject: re(m.subject, 'Fwd'), text: passedOn(m) })
    }
    setForwarding(false)
  }
  const resume = (d: KeptHere) => startWriting({ draft: d.id, mode: d.in_reply_to ? 'reply' : 'new', account: d.account, to: d.to, cc: d.cc, bcc: d.bcc, subject: d.subject, text: d.text, in_reply_to: d.in_reply_to, references: d.references, files: [], about: null })
  return { write, reply, forward, resume, forwarding }
}
