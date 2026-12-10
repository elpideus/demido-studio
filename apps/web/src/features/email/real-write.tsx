/* Writing mail, for real (DECISIONS Y12–Y14, Y16): a new message, a reply in its thread, a reply to everyone, a
   forward with its files, to whom it is for and to Cc and Bcc. The window floats over the corner, so what you
   answer stays readable. Closing it keeps the text as a draft in Demido, and in the server's Drafts folder where
   there is one; files are not kept with a draft. One of your models can write it or make it better, on your word
   ("Help me write"); nothing is sent by it. Sending cannot be undone, so the window asks once more, with the whole
   message in view. */
import { useRef, useState } from 'react'
import { ChevronDown, ChevronUp, Paperclip, SendHorizontal, Sparkles, Trash2, Undo2, X } from 'lucide-react'
import { coreSend } from '@/data/core'
import { toast } from '@/data/store'
import { useChoices, type Choice } from '@/desktop/change-this'
import { Button, Dialog, Icon, Select, Signal, Tip } from '@/ui'

interface KeyFacts { kept_in: 'keyring' | 'file'; ends_with: string }
export interface Account { id: string; address: string; label: string; preset: 'gmail' | 'other'; incoming: 'imap' | 'pop3'; has_labels: boolean; imap_host: string; imap_port: number; smtp_host: string; smtp_port: number; username: string; password: KeyFacts | null }
/** A file to send: read in the window, sent in base64. */
export interface Picked { name: string; content_type: string | null; base64: string; size: number }
/** A draft as the core keeps it (Y14). */
export interface KeptDraft { id: string; to: string; cc: string; bcc: string; subject: string; text: string; in_reply_to: string | null; references: string[]; updated_at: number; on_server: boolean }
export interface Composing {
  /** The kept draft this continues, if any. */
  draft: string | null
  mode: 'new' | 'reply' | 'replyAll' | 'forward'
  account: string
  to: string
  cc: string
  bcc: string
  subject: string
  text: string
  /** The message it answers, by its Message-ID, and the thread so far: a reply stays in its thread (Y12). */
  in_reply_to: string | null
  references: string[]
  files: Picked[]
  /** The message it answers, where it is: given to a model helping to write it, as someone else's words. */
  about?: { folder: string; uid: number } | null
}

/** The most that may be sent with one message: what Gmail takes. The core says the same (`MOST_FILES`). */
export const MOST_FILES = 25 * 1024 * 1024
export const bytes = (n: number) => (n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${Math.round(n / 1024)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`)
const TITLE = { new: 'New message', reply: 'Reply', replyAll: 'Reply to everyone', forward: 'Forward' } as const
const drafts = (account: string) => `/email/accounts/${encodeURIComponent(account)}/drafts`

/** A file's bytes in base64, as a message carries them. */
export function asBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result).replace(/^data:[^,]*,/, ''))
    reader.onerror = () => reject(reader.error ?? new Error('The file could not be read.'))
    reader.readAsDataURL(blob)
  })
}

/** Keeps what is being written as a draft; gives back its id. */
export async function keepDraft(c: Composing): Promise<KeptDraft> {
  return coreSend<KeptDraft>('PUT', drafts(c.account), { id: c.draft ?? '', to: c.to, cc: c.cc, bcc: c.bcc, subject: c.subject, text: c.text, in_reply_to: c.in_reply_to, references: c.references })
}

/** The model "Help me write" asked last, kept in this browser. */
const HELPER = 'demido.emailHelp'

/** What the person writes, and what follows it that is not theirs to rewrite: the message answered, quoted, or
    forwarded below (as `quote` and Forward put it). */
export function ownPart(text: string): [string, string] {
  const at = text.search(/\n\n(On [^\n]* wrote:\n|---------- Forwarded message ----------\n)/)
  return at < 0 ? [text, ''] : [text.slice(0, at), text.slice(at)]
}

/** The models that help with mail (Y16): the person's own, on this computer or at a provider. Not Claude Code or
    OpenCode, which have no tools for mail. The one asked last, kept in this browser, is chosen first. */
export function useMailModel(): [Choice[], Choice | undefined, (id: string) => void] {
  const choices = useChoices().filter((m) => !m.id.startsWith('claude-code/') && !m.id.startsWith('opencode/'))
  const [model, setModel] = useState(() => { try { return localStorage.getItem(HELPER) ?? '' } catch { return '' } })
  const choose = (id: string) => {
    setModel(id)
    try { localStorage.setItem(HELPER, id) } catch { /* asked again next time */ }
  }
  return [choices, choices.find((m) => m.id === model) ?? choices[0], choose]
}

/** "Help me write" (Y16): one of the person's models writes the message from their words, or makes what is written
    better. */
function Helper({ c, onWritten, onClose }: { c: Composing; onWritten: (text: string, model: string) => void; onClose: () => void }) {
  const [choices, chosen, setModel] = useMailModel()
  const [ask, setAsk] = useState('')
  const [busy, setBusy] = useState(false)
  const help = async () => {
    if (!chosen) return
    setBusy(true)
    setModel(chosen.id)
    try {
      // Only what the person writes is given and rewritten; the message quoted or forwarded below stays as it is.
      const [own, below] = ownPart(c.text)
      const done = await coreSend<{ text: string; model: string }>('POST', `/email/accounts/${encodeURIComponent(c.account)}/help`, {
        model: chosen.id, ask, to: c.to, subject: c.subject, text: own, folder: c.about?.folder ?? null, uid: c.about?.uid ?? null,
      })
      onWritten(`${done.text}${below}`, chosen.label)
    } catch (e) {
      toast(`Not written. ${(e as Error).message}`, undefined, 'task-failed')
    }
    setBusy(false)
  }
  return (
    <div className="email__helper" role="group" aria-label="Help me write">
      {choices.length === 0 ? (
        <Signal level="note">No model to write with: download one in Models, or choose one in Providers.</Signal>
      ) : (
        <>
          <input className="d-input" autoFocus placeholder={ownPart(c.text)[0].trim() ? 'What should change? Left empty: make it clearer and well put' : 'What should it say? "Yes, but not before Friday"'} value={ask}
            onChange={(e) => setAsk(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); void help() } if (e.key === 'Escape') onClose() }} />
          <Select label="The model that writes" value={chosen?.id ?? ''} onChange={setModel} options={choices.map((m) => ({ value: m.id, label: m.label }))} />
          <Button size="sm" variant="primary" disabled={busy} onClick={() => void help()}>{busy ? 'Writing…' : ownPart(c.text)[0].trim() ? 'Rewrite' : 'Write it'}</Button>
          <Button size="sm" variant="ghost" onClick={onClose}>Cancel</Button>
          <span className="d-type-caption d-text-tertiary">{c.about ? 'It reads the message you answer, as someone else’s words. ' : ''}Nothing is sent: you read it first.</span>
        </>
      )}
    </div>
  )
}

export function forgetDraft(account: string, id: string): Promise<void> {
  return coreSend<boolean>('DELETE', `${drafts(account)}/${encodeURIComponent(id)}`).then(() => undefined)
}

export function Compose({ accounts, composing, onChange, onDone }: { accounts: Account[]; composing: Composing; onChange: (c: Composing) => void; onDone: () => void }) {
  const [small, setSmall] = useState(false)
  const [sure, setSure] = useState(false)
  const [busy, setBusy] = useState(false)
  const [reading, setReading] = useState(false)
  const [copies, setCopies] = useState(Boolean(composing.cc || composing.bcc))
  const [helping, setHelping] = useState(false)
  /** What was written before a model rewrote it, for Undo. */
  const [before, setBefore] = useState<string | null>(null)
  const files = useRef<HTMLInputElement>(null)
  const c = composing
  const set = (patch: Partial<Composing>) => onChange({ ...c, ...patch })
  const from = accounts.find((a) => a.id === c.account) ?? accounts[0]
  const total = c.files.reduce((n, f) => n + f.size, 0)
  const tooBig = total > MOST_FILES
  const ready = /\S+@\S+/.test(c.to) && (c.subject.trim() !== '' || c.text.trim() !== '') && !tooBig
  const nothing = !c.to.trim() && !c.subject.trim() && !c.text.trim() && !c.files.length

  const attach = async (list: FileList | null) => {
    if (!list?.length) return
    setReading(true)
    try {
      const read = await Promise.all(Array.from(list).map(async (f) => ({ name: f.name, content_type: f.type || null, base64: await asBase64(f), size: f.size })))
      onChange({ ...c, files: [...c.files, ...read] })
    } catch (e) {
      toast(`Not attached. ${(e as Error).message}`, undefined, 'task-failed')
    }
    setReading(false)
    if (files.current) files.current.value = ''
  }
  /** A draft belongs to its account: written from another, the old one is thrown away and a new one kept. */
  const fromAccount = (id: string) => {
    if (c.draft) void forgetDraft(c.account, c.draft).catch(() => undefined)
    set({ account: id, draft: null })
  }
  const close = async () => {
    if (nothing) {
      if (c.draft) await forgetDraft(c.account, c.draft).catch(() => undefined)
      onDone()
      return
    }
    try {
      const kept = await keepDraft(c)
      const where = kept.on_server ? 'Kept as a draft, here and in the server’s Drafts folder.' : 'Kept as a draft.'
      toast(c.files.length ? `${where} Its files are not kept with it: attach them again when you send it.` : where)
      onDone()
    } catch (e) {
      toast(`Not kept. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const discard = async () => {
    if (c.draft) await forgetDraft(c.account, c.draft).catch(() => undefined)
    onDone()
  }
  const send = async () => {
    setBusy(true)
    try {
      // Its draft goes with it: the core forgets it once it is sent, on the server too.
      await coreSend('POST', `/email/accounts/${encodeURIComponent(from.id)}/send`, {
        to: c.to, cc: c.cc, bcc: c.bcc, subject: c.subject, text: c.text, in_reply_to: c.in_reply_to, references: c.references, draft: c.draft,
        files: c.files.map((f) => ({ name: f.name, content_type: f.content_type, base64: f.base64 })),
      })
      toast(`Sent from ${from.address} to ${c.to}.`, undefined, 'task-done')
      onDone()
    } catch (e) {
      toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed')
      setSure(false)
    }
    setBusy(false)
  }

  return (
    <section className="email__compose" data-small={small ? '' : undefined} aria-label={TITLE[c.mode]}>
      <header className="email__compose-head">
        <span className="d-type-headline">{TITLE[c.mode]}{small && c.subject ? `: ${c.subject}` : ''}</span>
        <span className="app-spacer" />
        <Tip label={small ? 'Open' : 'Make small'}><Button variant="ghost" size="sm" iconOnly aria-label={small ? 'Open' : 'Make small'} onClick={() => setSmall(!small)}><Icon icon={small ? ChevronUp : ChevronDown} /></Button></Tip>
        <Tip label="Close and keep as a draft"><Button variant="ghost" size="sm" iconOnly aria-label="Close and keep as a draft" onClick={() => void close()}><Icon icon={X} /></Button></Tip>
      </header>
      {!small && (
        <>
          <div className="email__compose-fields">
            <label><span>From</span><Select label="From" value={from.id} onChange={fromAccount} options={accounts.map((a) => ({ value: a.id, label: `${a.label} · ${a.address}` }))} /></label>
            <label><span>To</span><span className="app-row" style={{ gap: 'var(--d-space-4)' }}><input className="d-input" type="text" autoFocus={c.mode === 'new' || c.mode === 'forward'} placeholder="name@example.com, another@example.com" value={c.to} onChange={(e) => set({ to: e.target.value })} />
              {!copies && <Tip label="Send copies to others, seen or unseen"><Button variant="ghost" size="sm" onClick={() => setCopies(true)}>Cc Bcc</Button></Tip>}</span></label>
            {copies && <label><span>Cc</span><input className="d-input" type="text" placeholder="Also to, seen by everyone" value={c.cc} onChange={(e) => set({ cc: e.target.value })} /></label>}
            {copies && <label><span>Bcc</span><input className="d-input" type="text" placeholder="Also to, unseen by the others" value={c.bcc} onChange={(e) => set({ bcc: e.target.value })} /></label>}
            <label><span>Subject</span><input className="d-input" type="text" value={c.subject} onChange={(e) => set({ subject: e.target.value })} /></label>
          </div>
          <textarea className="email__compose-body" aria-label="Message" autoFocus={c.mode === 'reply' || c.mode === 'replyAll'} placeholder="Write your message" value={c.text}
            onChange={(e) => set({ text: e.target.value })} />
          {helping && <Helper c={c} onClose={() => setHelping(false)} onWritten={(text, model) => { setBefore(c.text); set({ text }); setHelping(false); toast(`Written by ${model}. Read it before you send it.`) }} />}
          {(c.files.length > 0 || reading) && (
            <div className="app-row email__compose-files">
              {c.files.map((f, i) => (
                <span key={`${f.name}-${i}`} className="d-chip"><Icon icon={Paperclip} size="sm" />{f.name} <span className="d-text-tertiary">{bytes(f.size)}</span>
                  <button type="button" className="mk__mini" style={{ opacity: 1 }} aria-label={`Remove ${f.name}`} onClick={() => set({ files: c.files.filter((_, j) => j !== i) })}><Icon icon={X} size="sm" /></button></span>
              ))}
              {reading && <span className="d-type-caption d-text-tertiary">Reading the files…</span>}
              {tooBig && <Signal level="caution">{bytes(total)} of files: a message carries {bytes(MOST_FILES)} at most.</Signal>}
            </div>
          )}
          <footer className="email__compose-foot">
            <Button variant="primary" size="sm" disabled={!ready || reading} onClick={() => setSure(true)}><Icon icon={SendHorizontal} size="sm" />Send…</Button>
            <input ref={files} type="file" multiple hidden onChange={(e) => void attach(e.target.files)} />
            <Tip label="Attach files"><Button variant="ghost" size="sm" iconOnly aria-label="Attach files" onClick={() => files.current?.click()}><Icon icon={Paperclip} /></Button></Tip>
            <Tip label="Help me write: one of your models writes it, or makes it better"><Button variant="ghost" size="sm" iconOnly pressed={helping} aria-label="Help me write" onClick={() => setHelping(!helping)}><Icon icon={Sparkles} /></Button></Tip>
            {before !== null && <Tip label="Back to what you wrote"><Button variant="ghost" size="sm" onClick={() => { set({ text: before }); setBefore(null) }}><Icon icon={Undo2} size="sm" />Undo</Button></Tip>}
            <span className="app-spacer" />
            {c.in_reply_to && <span className="d-type-caption d-text-tertiary">In the same thread</span>}
            <Tip label="Throw this message away"><Button variant="ghost" size="sm" iconOnly aria-label="Throw this message away" onClick={() => void discard()}><Icon icon={Trash2} /></Button></Tip>
          </footer>
        </>
      )}
      {sure && (
        <Dialog open wide onOpenChange={(o) => !o && setSure(false)} title="Send this message?" text="Sending cannot be undone: once it has gone, it is in their mailbox."
          actions={<><Button onClick={() => setSure(false)}>Back to it</Button><Button variant="primary" disabled={busy} onClick={() => void send()}>{busy ? 'Sending…' : 'Send'}</Button></>}>
          <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}>
            <p className="d-mono">From: {from.address}<br />To: {c.to}{c.cc.trim() && <><br />Cc: {c.cc}</>}{c.bcc.trim() && <><br />Bcc: {c.bcc} (the others do not see this)</>}<br />Subject: {c.subject || '(no subject)'}{c.files.length > 0 && <><br />Files: {c.files.map((f) => `${f.name} (${bytes(f.size)})`).join(', ')}</>}</p>
            <div className="d-prose" style={{ whiteSpace: 'pre-wrap', maxHeight: '18rem', overflow: 'auto' }}>{c.text}</div>
          </div>
        </Dialog>
      )}
    </section>
  )
}
