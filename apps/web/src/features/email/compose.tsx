/* Writing mail (DECISIONS Y12–Y14, Y16): a new message, a reply in its thread, a reply to everyone, a
   forward with its files, to whom it is for and to Cc and Bcc. It stands over the corner, so what you
   answer stays readable, or over the whole window. Closing it keeps the text as a draft in Demido, and in the server's
   Drafts folder where there is one; files are not kept with a draft. Sending cannot be undone, so the window asks once more,
   with the whole message in view. */
import { useRef, useState, type ClipboardEvent, type DragEvent, type KeyboardEvent } from 'react'
import { ChevronDown, ChevronUp, Maximize2, Minimize2, Paperclip, SendHorizontal, Sparkles, Trash2, Undo2, X } from 'lucide-react'
import { coreSend } from '@/data/core'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, cx, Dialog, Icon, Select, Signal, Tip } from '@/ui'
import { shortSize } from '@/ui/format'
import { Helper } from './help'
import { To } from './to'
import { calledIn, people, type Person } from './words'
import { changeFiles, changeWritten, closeWritten, draftsChanged, endWritten, NO_FILES, throwAway, useFiles, useSending, useWritten, writtenNow, type Written } from './writing'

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
  about?: { account: string; folder: string; uid: number } | null
}

/** The most that may be sent with one message: what Gmail takes. The core says the same (`MOST_FILES`). */
const MOST_FILES = 25 * 1024 * 1024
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
export async function keepDraft(c: Omit<Composing, 'files'>): Promise<KeptDraft> {
  return coreSend<KeptDraft>('PUT', drafts(c.account), { id: c.draft ?? '', to: c.to, cc: c.cc, bcc: c.bcc, subject: c.subject, text: c.text, in_reply_to: c.in_reply_to, references: c.references })
}
export function forgetDraft(account: string, id: string): Promise<void> {
  return coreSend<boolean>('DELETE', `${drafts(account)}/${encodeURIComponent(id)}`).then(() => undefined)
}

/** The pane a message is written in: one at a time, kept in writing.ts, so that it is there again after the screen was
    left or the page read again. `known`: whom the person has mail with. */
export function Compose({ accounts, known, onSent }: { accounts: Account[]; known: Person[]; onSent: (account: string) => void }) {
  const c = useWritten()
  return c && <Writing key={c.key} c={c} accounts={accounts} known={known} onSent={onSent} />
}

/** Addresses, without the comma that waits for one more. */
const tidy = (line: string) => line.replace(/[\s,;]+$/, '').trim()

function Writing({ c, accounts, known, onSent }: { c: Written; accounts: Account[]; known: Person[]; onSent: (account: string) => void }) {
  const [sure, setSure] = useState(false)
  const [reading, setReading] = useState(false)
  const [copies, setCopies] = useState(Boolean(c.cc || c.bcc))
  const [helping, setHelping] = useState(false)
  const [over, setOver] = useState(false)
  /** What was written before a model rewrote it, for Undo. */
  const [before, setBefore] = useState<string | null>(null)
  const full = useSetting('ui.email.full', false)
  const input = useRef<HTMLInputElement>(null)
  const busy = useSending((s) => s.key === c.key)
  const files = useFiles((s) => s[c.key]) ?? NO_FILES
  // The page was read again since they were attached: their names are known, and nothing else.
  const lost = c.named.filter((name) => !files.some((f) => f.name === name))
  const small = c.small
  const set = (patch: Partial<Written>) => void changeWritten(c.key, () => patch)
  const from = accounts.find((a) => a.id === c.account) ?? accounts[0]!
  const total = files.reduce((n, f) => n + f.size, 0)
  const tooBig = total > MOST_FILES
  // The first thing that is missing, said where Send is.
  const odd = [c.to, c.cc, c.bcc].flatMap(people).find((p) => !/^\S+@\S+$/.test(p.address))
  const missing = !/\S+@\S+/.test(`${c.to} ${c.cc} ${c.bcc}`) ? 'Say who it is for.' : !/\S+@\S+/.test(c.to) ? 'Put somebody in To.' : odd ? `“${odd.name || odd.address}” is not an address.` : !c.subject.trim() && !c.text.trim() ? 'Write something first.' : tooBig ? 'Its files are too large together.' : lost.length ? 'A file is missing.' : reading ? 'Its files are still being read.' : null

  const attach = async (list: FileList | File[] | null) => {
    if (!list?.length) return
    setReading(true)
    try {
      const read = await Promise.all(Array.from(list).map(async (f) => ({ name: f.name, content_type: f.type || null, base64: await asBase64(f), size: f.size })))
      if (!changeFiles(c.key, (was) => [...was, ...read])) toast('Not attached: that message is closed.', undefined, 'task-failed')
    } catch (e) {
      toast(`Not attached. ${(e as Error).message}`, undefined, 'task-failed')
    }
    setReading(false)
    if (input.current) input.current.value = ''
  }
  /** A draft belongs to its account: written from another, the old one is thrown away and a new one kept. */
  const fromAccount = (id: string) => {
    if (c.draft) void forgetDraft(c.account, c.draft).then(() => draftsChanged(c.account), () => undefined)
    set({ account: id, draft: null })
  }
  /** A model's words, for the text it was given. What the person typed meanwhile is never written over. */
  const written = (given: string, text: string, model: string) => {
    const put = () => {
      const was = writtenNow()
      if (was?.key !== c.key) return
      setBefore(was.text); set({ text }); setHelping(false)
    }
    if (writtenNow()?.key !== c.key) return
    if (writtenNow()?.text !== given) { toast(`You went on typing while ${model} was writing, so your text was left as it is.`, { label: 'Use its text', run: put }); return }
    put()
    toast(`Written by ${model}. Read it before you send it.`)
  }
  const send = async () => {
    if (useSending.getState().key) return
    useSending.setState({ key: c.key })
    try {
      // Its draft goes with it: the core forgets it once it is sent, on the server too.
      await coreSend('POST', `/email/accounts/${encodeURIComponent(from.id)}/send`, {
        to: tidy(c.to), cc: tidy(c.cc), bcc: tidy(c.bcc), subject: c.subject, text: c.text, in_reply_to: c.in_reply_to, references: c.references, draft: c.draft,
        files: files.map((f) => ({ name: f.name, content_type: f.content_type, base64: f.base64 })),
      })
      endWritten(c.key)
      onSent(from.id)
      toast(`Sent from ${from.address} to ${tidy(c.to)}.`, undefined, 'task-done')
    } catch (e) {
      toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed')
      setSure(false)
    }
    useSending.setState({ key: null })
  }

  const drop = (e: DragEvent) => { setOver(false); if (!e.dataTransfer.files.length) return; e.preventDefault(); void attach(e.dataTransfer.files) }
  const paste = (e: ClipboardEvent) => { const some = [...e.clipboardData.files]; if (!some.length || e.clipboardData.types.includes('text/plain')) return; e.preventDefault(); void attach(some) }
  const press = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing || busy || sure) return
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); if (!missing) setSure(true); else toast(missing) }
    else if (e.key === 'Escape' && !e.defaultPrevented) { e.preventDefault(); closeWritten(c.key) }
  }
  const fold = () => changeWritten(c.key, (w) => ({ small: !w.small, touched: w.touched }))

  return (
    <section className="mail__write" data-small={small ? '' : undefined} data-full={full && !small ? '' : undefined} data-over={over ? '' : undefined} aria-label={TITLE[c.mode]} onKeyDown={press} onPaste={paste}
      onDragOver={(e) => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); setOver(true) } }} onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false) }} onDrop={drop}>
      <header className="mail__write-head" onDoubleClick={fold}>
        <h2 dir="auto">{(small && c.subject.trim()) || TITLE[c.mode]}</h2>
        <Tip label={small ? 'Open' : 'Make small'}><Button variant="ghost" size="sm" iconOnly aria-label={small ? 'Open' : 'Make small'} onClick={fold}><Icon icon={small ? ChevronUp : ChevronDown} /></Button></Tip>
        {!small && <Tip label={full ? 'Back to the corner' : 'Over the whole window'}><Button variant="ghost" size="sm" iconOnly className="mail__write-full" aria-label={full ? 'Back to the corner' : 'Over the whole window'} onClick={() => setSetting('ui.email.full', full ? undefined : true)}><Icon icon={full ? Minimize2 : Maximize2} size="sm" /></Button></Tip>}
        <Tip label="Close and keep as a draft"><Button variant="ghost" size="sm" iconOnly aria-label="Close and keep as a draft" disabled={busy} onClick={() => closeWritten(c.key)}><Icon icon={X} /></Button></Tip>
      </header>
      {!small && (
        <>
          <div className="mail__lines" inert={busy}>
            {accounts.length > 1 && <div className="mail__field"><span>From</span><Select label="From" value={from.id} onChange={fromAccount} options={accounts.map((a) => ({ value: a.id, label: a.label === a.address ? calledIn(a.address, 60) : `${calledIn(a.label)} · ${calledIn(a.address, 40)}` }))} /></div>}
            <div className="mail__field"><span>To</span><To label="To" known={known} autoFocus={c.mode === 'new' || c.mode === 'forward'} placeholder="name@example.com, another@example.com" value={c.to} onChange={(to) => set({ to })} />
              {!copies && <Tip label="Send copies to others, seen or unseen"><Button variant="ghost" size="sm" onClick={() => setCopies(true)}>Cc Bcc</Button></Tip>}</div>
            {copies && <div className="mail__field"><span>Cc</span><To label="Cc" known={known} placeholder="Seen by everyone" value={c.cc} onChange={(cc) => set({ cc })} /></div>}
            {copies && <div className="mail__field"><span>Bcc</span><To label="Bcc" known={known} placeholder="Unseen by the others" value={c.bcc} onChange={(bcc) => set({ bcc })} /></div>}
            <div className="mail__field"><span>Subject</span><input className="mail__line" type="text" aria-label="Subject" value={c.subject} onChange={(e) => set({ subject: e.target.value })} /></div>
          </div>
          <textarea className="mail__write-text" dir="auto" readOnly={busy} aria-label="Message" autoFocus={c.mode === 'reply' || c.mode === 'replyAll'} placeholder="Write your message" value={c.text} onFocus={(e) => { if (!c.touched) e.target.setSelectionRange(0, 0) }}
            onChange={(e) => set({ text: e.target.value })} />
          {helping && <Helper c={c} onClose={() => setHelping(false)} onWritten={written} />}
          {(files.length > 0 || reading || lost.length > 0) && (
            <div className="mail__write-files">
              {files.map((f, i) => (
                <span key={`${f.name}-${i}`} className="d-chip" title={f.name}><Icon icon={Paperclip} size="sm" /><span className="mail__write-file">{f.name}</span><small>{shortSize(f.size)}</small>
                  <button type="button" className="mail__off" aria-label={`Remove ${f.name}`} onClick={() => changeFiles(c.key, (was) => was.filter((x) => x !== f))}><Icon icon={X} size="sm" /></button></span>
              ))}
              {reading && <span className="d-type-caption d-text-tertiary">Reading the files…</span>}
              {tooBig && <Signal level="caution">{shortSize(total)} of files: a message carries {shortSize(MOST_FILES)} at most.</Signal>}
              {lost.length > 0 && <Signal level="caution" actions={<Button size="sm" onClick={() => set({ named: files.map((f) => f.name) })}>Send without {lost.length === 1 ? 'it' : 'them'}</Button>}>{lost.join(', ')} {lost.length === 1 ? 'is' : 'are'} not here any more: files are held only while this page is open. Attach {lost.length === 1 ? 'it' : 'them'} again.</Signal>}
            </div>
          )}
          <footer className="mail__write-foot">
            <Tip label={missing ?? 'You see the whole message once more first'}><span className="mail__send"><Button variant="primary" size="sm" disabled={Boolean(missing) || busy} onClick={() => setSure(true)}><Icon icon={SendHorizontal} size="sm" />Send…</Button></span></Tip>
            <input ref={input} type="file" multiple hidden onChange={(e) => void attach(e.target.files)} />
            <Tip label="Attach files, or drop them here"><Button variant="ghost" size="sm" iconOnly aria-label="Attach files" disabled={busy} onClick={() => input.current?.click()}><Icon icon={Paperclip} /></Button></Tip>
            <Tip label="One of your models writes it, or makes it better"><Button variant="ghost" size="sm" pressed={helping} disabled={busy} onClick={() => setHelping(!helping)}><Icon icon={Sparkles} size="sm" />Help me write</Button></Tip>
            {before !== null && <Tip label="Back to what you wrote"><Button variant="ghost" size="sm" onClick={() => { set({ text: before }); setBefore(null) }}><Icon icon={Undo2} size="sm" />Undo</Button></Tip>}
            <span className="mail__gap" />
            {c.in_reply_to && <span className="mail__in-thread">In the same thread</span>}
            <Tip label="Throw this message away"><Button variant="ghost" size="sm" iconOnly aria-label="Throw this message away" disabled={busy} onClick={() => throwAway(c.key)}><Icon icon={Trash2} /></Button></Tip>
          </footer>
        </>
      )}
      {sure && (
        <Dialog open wide onOpenChange={(o) => !o && !busy && setSure(false)} title="Send this message?" text="Sending cannot be undone: once it has gone, it is in their mailbox."
          actions={<><Button disabled={busy} onClick={() => setSure(false)}>Back to it</Button><Button variant="primary" autoFocus disabled={busy} onClick={() => void send()}>{busy ? 'Sending…' : 'Send'}</Button></>}>
          <dl className="mail__whole mail__whole--sure">
            {([['From', from.address], ['To', tidy(c.to)], ['Cc', tidy(c.cc)], ['Bcc', tidy(c.bcc) && `${tidy(c.bcc)} (the others do not see this)`], ['Subject', c.subject || '(no subject)'], ['Files', files.map((f) => `${f.name} (${shortSize(f.size)})`).join(', ')]] as const).filter(([, v]) => v).map(([k, v]) => <div key={k}><dt>{k}</dt><dd dir="auto">{v}</dd></div>)}
          </dl>
          <div className={cx('mail__sure-text', !c.text.trim() && 'd-text-tertiary')} dir="auto" tabIndex={0}>{c.text.trim() ? c.text : '(It has no text.)'}</div>
        </Dialog>
      )}
    </section>
  )
}
