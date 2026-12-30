/* Writing mail (DECISIONS Y12–Y14, Y16): a new message, a reply in its thread, a reply to everyone, a
   forward with its files, to whom it is for and to Cc and Bcc. It stands over the corner, so what you
   answer stays readable, or over the whole window. Closing it keeps it as a draft in Demido, with its files, and in the
   server's Drafts folder where there is one.

   Send hands it to the core, which waits a few seconds in which it can be had back (DECISIONS Y28), or until the time the
   person chose. Where they turned that off, or where something seems forgotten, the window asks once more first, with the
   whole message in view. */
import { useEffect, useRef, useState, type ClipboardEvent, type DragEvent, type KeyboardEvent } from 'react'
import { ChevronDown, ChevronUp, Clock, Maximize2, Minimize2, Paperclip, SendHorizontal, Sparkles, Trash2, Undo2, X } from 'lucide-react'
import { coreSend } from '@/data/core'
import { freshId } from '@/data/ids'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, cx, Dialog, Icon, Menu, Select, Signal, Tip } from '@/ui'
import { moment, shortSize } from '@/ui/format'
import { Helper, ownPart } from './help'
import { filesOf, saySent, takeBack, type OutMail } from './sent'
import { To } from './to'
import { IF_OFF, timeEntries, WhenDialog } from './when'
import { calledIn, isAddress, people, QUOTED, signed } from './words'
import { changeFiles, changeWritten, closeWritten, draftsChanged, endWritten, filesBack, NO_FILES, settled, throwAway, useFiles, useSending, useWritten, writtenNow, type Written } from './writing'

interface KeyFacts { kept_in: 'keyring' | 'file'; ends_with: string }
export interface Account {
  id: string; address: string; label: string; preset: 'gmail' | 'other'; incoming: 'imap' | 'pop3'; has_labels: boolean; imap_host: string; imap_port: number; smtp_host: string; smtp_port: number; username: string; password: KeyFacts | null
  /** The person's name, as those they write to see it, and what is put under their mail. */
  name?: string; signature?: string
  /** The other addresses whose mail comes here, and which it may be sent from (Y36). */
  also?: string[]
  /** Whether models use it: when no account is named, only when it is, or never (DECISIONS Y21). */
  models?: 'first' | 'named' | 'never'
  /** When it was last looked at, and why that did not work when it was last tried. */
  checked_at?: number | null; problem?: string | null
}
/** The message a mail answers or passes on, marked so once that went. */
export interface Answered { account: string; folder: string; uid: number; validity: number | null; how: 'reply' | 'forward' }
/** A file to send: read in the window, sent in base64. */
export interface Picked { name: string; content_type: string | null; base64: string; size: number }
/** A draft as the core keeps it (Y14). */
export interface KeptDraft { id: string; from?: string; to: string; cc: string; bcc: string; subject: string; text: string; in_reply_to: string | null; references: string[]; updated_at: number; on_server: boolean; answers?: Answered | null; /** The files kept with it. */ kept_files?: { name: string; content_type: string; size: number }[] }
export interface Composing {
  /** The kept draft this continues, if any. */
  draft: string | null
  mode: 'new' | 'reply' | 'replyAll' | 'forward'
  account: string
  /** The address it is sent from, where that is not the account's own. */
  from?: string
  to: string
  cc: string
  bcc: string
  subject: string
  text: string
  /** The message it answers, by its Message-ID, and the thread so far: a reply stays in its thread (Y12). */
  in_reply_to: string | null
  references: string[]
  files: Picked[]
  /** The names of files that are kept with the draft it goes on with, and not here yet. */
  named?: string[]
  /** The message it answers, where it is: given to a model helping to write it, as someone else's words. */
  answers?: Answered | null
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

/** Keeps what is being written as a draft. `files`: `null` leaves those that are kept with it already. */
export async function keepDraft(c: Omit<Composing, 'files'>, files: Picked[] | null): Promise<KeptDraft> {
  return coreSend<KeptDraft>('PUT', drafts(c.account), {
    id: c.draft ?? '', from: c.from ?? '', to: c.to, cc: c.cc, bcc: c.bcc, subject: c.subject, text: c.text, in_reply_to: c.in_reply_to, references: c.references, answers: c.answers ?? null,
    files: files && files.map((f) => ({ name: f.name, content_type: f.content_type, base64: f.base64 })),
  })
}
export function forgetDraft(account: string, id: string): Promise<void> {
  return coreSend<boolean>('DELETE', `${drafts(account)}/${encodeURIComponent(id)}`).then(() => undefined)
}

/** The pane a message is written in: one at a time, kept in writing.ts, so that it is there again after the screen was
    left or the page read again. `onBack`: goes on with one that was had back. */
export function Compose({ accounts, onSent, onBack }: { accounts: Account[]; onSent: (account: string) => void; onBack: (d: KeptDraft & { account: string }) => void }) {
  const c = useWritten()
  return c && <Writing key={c.key} c={c} accounts={accounts} onSent={onSent} onBack={onBack} />
}

/** What seems forgotten: said, never decided for the person. In the languages a file is most often spoken of here. */
export function doubts(c: Pick<Written, 'subject' | 'text' | 'mode'>, files: number, signature = ''): string[] {
  const own = ownPart(c.text)[0], unsigned = signed(c.text, signature, ''), quoted = unsigned.search(QUOTED)
  return [
    ...(!files && /\b(attached|attachments?|attaching|enclosed)\b|\ballegat[oaie]\b|angehängt|\bim anhang\b|\bci-joint|\badjunt[oa]s?\b/i.test(own) ? ['It speaks of a file, and none is attached.'] : []),
    ...(!c.subject.trim() ? ['It has no subject.'] : []),
    ...(!(quoted < 0 ? unsigned : unsigned.slice(0, quoted)).trim() && !files && c.mode !== 'forward' ? ['You wrote nothing in it.'] : []),
  ]
}

/** Addresses, without the comma that waits for one more. */
const tidy = (line: string) => line.replace(/[\s,;]+$/, '').trim()

/** Whether what waits to be sent is what was just given to be: in all that decides who gets what, and when. */
const isIt = (out: OutMail, account: string, mail: { from: string | null; to: string; cc: string; bcc: string; subject: string; text: string; files: { name: string }[]; at: number | null }) =>
  out.account === account && (out.from ?? '') === (mail.from ?? '') && (['to', 'cc', 'bcc', 'subject', 'text'] as const).every((k) => out[k] === mail[k])
  && out.files.join('\n') === mail.files.map((f) => f.name).join('\n') && (mail.at === null ? !out.later : out.later && out.due_at === mail.at)

function Writing({ c, accounts, onSent, onBack }: { c: Written; accounts: Account[]; onSent: (account: string) => void; onBack: (d: KeptDraft & { account: string }) => void }) {
  /** Asked once more before it goes: now (`null`), or at that time. */
  const [sure, setSure] = useState<{ at: number | null } | null>(null)
  const [choosing, setChoosing] = useState(false)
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
  const undo = useSetting<string>('email.undoSeconds', '10') !== '0'
  // Known by their names alone: the page was read again since they were attached, or they are kept with the draft that is
  // gone on with. They are had back from there.
  const missed = c.named.filter((name) => !files.some((f) => f.name === name))
  const [fetching, setFetching] = useState(Boolean(missed.length && c.draft))
  const lost = fetching ? [] : missed
  useEffect(() => {
    if (!missed.length || !c.draft) return
    let here = true
    filesOf(c.account, c.draft).then((all) => { filesBack(c.key, all.filter((f) => c.named.includes(f.name))) }, () => {}).finally(() => { if (here) setFetching(false) })
    return () => { here = false }
  }, [])
  const small = c.small
  const set = (patch: Partial<Written>) => void changeWritten(c.key, () => patch)
  const from = accounts.find((a) => a.id === c.account) ?? accounts[0]!
  const total = files.reduce((n, f) => n + f.size, 0)
  const tooBig = total > MOST_FILES
  // The first thing that is missing, said where Send is.
  const odd = [c.to, c.cc, c.bcc].flatMap(people).find((p) => !isAddress(p.address))
  const missing = !/\S+@\S+/.test(`${c.to} ${c.cc} ${c.bcc}`) ? 'Say who it is for.' : !/\S+@\S+/.test(c.to) ? 'Put somebody in To.' : odd ? `“${odd.name || odd.address}” is not an address.` : !c.subject.trim() && !c.text.trim() && !files.length ? 'Write something first.' : tooBig ? 'Its files are too large together.' : lost.length ? 'A file is missing.' : reading || fetching ? 'Its files are still being read.' : null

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
  /** A draft belongs to its account: written from another, the old one is thrown away and a new one kept. Each has its own
      signature. */
  const sentFrom = (as: string) => {
    const [id = '', address] = as.split(/\/(.*)/s)
    if (id === c.account) { set({ from: address }); return }
    const was = c.draft, of = c.account
    if (was) void settled(c.key).then(() => forgetDraft(of, was)).then(() => draftsChanged(of), () => undefined)
    set({ account: id, from: address, draft: null, text: signed(c.text, from.signature ?? '', accounts.find((a) => a.id === id)?.signature ?? '') })
    if (files.length) changeFiles(c.key, (all) => all)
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
  const send = async (at: number | null) => {
    if (useSending.getState().key) return
    useSending.setState({ key: c.key })
    const mail = {
      from: c.from || null, to: tidy(c.to), cc: tidy(c.cc), bcc: tidy(c.bcc), subject: c.subject, text: c.text, in_reply_to: c.in_reply_to, references: c.references, answers: c.answers ?? null, at,
      files: files.map((f) => ({ name: f.name, content_type: f.content_type, base64: f.base64 })),
    }
    const give = (key: string, draft: string | null) => coreSend<OutMail>('POST', `/email/accounts/${encodeURIComponent(from.id)}/send`, { ...mail, key, draft })
    try {
      // What is on its way to the drafts gets there first: its draft goes with it, on the server too.
      await settled(c.key)
      let out = await give(c.key, writtenNow()?.key === c.key ? writtenNow()!.draft : c.draft)
      // It was taken once before, when no answer reached this window, and written on since: that one is had back.
      if (!isIt(out, from.id, mail)) {
        const was = await takeBack(out)
        if (!was) { useSending.setState({ key: null }); return }
        out = await give(freshId(), was.id)
      }
      endWritten(c.key)
      onSent(from.id)
      saySent(out, onBack)
    } catch (e) {
      toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed')
      setSure(null)
    }
    useSending.setState({ key: null })
  }
  const unsure = doubts(c, c.named.length, from.signature)
  /** Sends it, or asks first where that cannot be taken back, or something seems forgotten. */
  const go = (at: number | null) => { if (missing) toast(missing); else if (unsure.length || (!undo && at === null)) setSure({ at }); else void send(at) }

  const drop = (e: DragEvent) => { setOver(false); if (!e.dataTransfer.files.length) return; e.preventDefault(); void attach(e.dataTransfer.files) }
  const paste = (e: ClipboardEvent) => { const some = [...e.clipboardData.files]; if (!some.length || e.clipboardData.types.includes('text/plain')) return; e.preventDefault(); void attach(some) }
  const press = (e: KeyboardEvent) => {
    if (e.nativeEvent.isComposing || busy || sure || choosing) return
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); go(null) }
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
            {(accounts.length > 1 || Boolean(from.also?.length)) && <div className="mail__field"><span>From</span><Select label="From" value={c.from ? `${from.id}/${c.from}` : from.id} onChange={sentFrom} options={accounts.flatMap((a) => [a.address, ...(a.also ?? [])].map((address) => ({ value: address === a.address ? a.id : `${a.id}/${address}`, label: a.label === a.address ? calledIn(address, 60) : `${calledIn(a.label)} · ${calledIn(address, 40)}` })))} /></div>}
            <div className="mail__field"><span>To</span><To label="To" autoFocus={c.mode === 'new' || c.mode === 'forward'} placeholder="name@example.com, another@example.com" value={c.to} onChange={(to) => set({ to })} />
              {!copies && <Tip label="Send copies to others, seen or unseen"><Button variant="ghost" size="sm" onClick={() => setCopies(true)}>Cc Bcc</Button></Tip>}</div>
            {copies && <div className="mail__field"><span>Cc</span><To label="Cc" placeholder="Seen by everyone" value={c.cc} onChange={(cc) => set({ cc })} /></div>}
            {copies && <div className="mail__field"><span>Bcc</span><To label="Bcc" placeholder="Unseen by the others" value={c.bcc} onChange={(bcc) => set({ bcc })} /></div>}
            <div className="mail__field"><span>Subject</span><input className="mail__line" type="text" aria-label="Subject" value={c.subject} onChange={(e) => set({ subject: e.target.value })} /></div>
          </div>
          <textarea className="mail__write-text" dir="auto" readOnly={busy} aria-label="Message" autoFocus={c.mode === 'reply' || c.mode === 'replyAll'} placeholder="Write your message" value={c.text} onFocus={(e) => { if (!c.touched) e.target.setSelectionRange(0, 0) }}
            onChange={(e) => set({ text: e.target.value })} />
          {helping && <Helper c={c} onClose={() => setHelping(false)} onWritten={written} />}
          {(files.length > 0 || reading || missed.length > 0) && (
            <div className="mail__write-files">
              {files.map((f, i) => (
                <span key={`${f.name}-${i}`} className="d-chip" title={f.name}><Icon icon={Paperclip} size="sm" /><span className="mail__write-file">{f.name}</span><small>{shortSize(f.size)}</small>
                  <button type="button" className="mail__off" aria-label={`Remove ${f.name}`} onClick={() => changeFiles(c.key, (was) => was.filter((x) => x !== f))}><Icon icon={X} size="sm" /></button></span>
              ))}
              {(reading || (fetching && missed.length > 0)) && <span className="d-type-caption d-text-tertiary">Reading the files…</span>}
              {tooBig && <Signal level="caution">{shortSize(total)} of files: a message carries {shortSize(MOST_FILES)} at most.</Signal>}
              {lost.length > 0 && <Signal level="caution" actions={<Button size="sm" onClick={() => set({ named: files.map((f) => f.name) })}>Send without {lost.length === 1 ? 'it' : 'them'}</Button>}>{lost.join(', ')} {lost.length === 1 ? 'is' : 'are'} not here any more. Attach {lost.length === 1 ? 'it' : 'them'} again.</Signal>}
            </div>
          )}
          <footer className="mail__write-foot">
            <span className="mail__send">
              <Tip label={missing ?? (undo ? 'You can undo it for a few seconds' : 'You see the whole message once more first')}><span><Button variant="primary" size="sm" disabled={Boolean(missing) || busy} onClick={() => go(null)}><Icon icon={SendHorizontal} size="sm" />{busy ? 'Sending…' : undo ? 'Send' : 'Send…'}</Button></span></Tip>
              <Menu side="top" trigger={<Button variant="primary" size="sm" iconOnly aria-label="Send it later" disabled={Boolean(missing) || busy}><Icon icon={ChevronUp} size="sm" /></Button>} items={[{ kind: 'label', label: 'Send it later' }, ...timeEntries(go, () => setChoosing(true))]} />
            </span>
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
      {choosing && <WhenDialog title="Send it later" text={`Demido keeps it and sends it at that time, also with this window closed. ${IF_OFF}`} act="Send it then" onPick={go} onClose={() => setChoosing(false)} />}
      {sure && (
        <Dialog open wide onOpenChange={(o) => !o && !busy && setSure(null)} title="Send this message?" text={[...unsure, !undo && sure.at === null ? 'Once it has gone, it is in their mailbox and cannot be had back.' : ''].filter(Boolean).join(' ')}
          actions={<><Button disabled={busy} onClick={() => setSure(null)}>Back to it</Button><Button variant="primary" autoFocus disabled={busy} onClick={() => void send(sure.at)}>{busy ? 'Sending…' : sure.at ? 'Send it then' : 'Send'}</Button></>}>
          <dl className="mail__whole mail__whole--sure">
            {([['From', from.name ? `${from.name} <${c.from ?? from.address}>` : c.from ?? from.address], ['To', tidy(c.to)], ['Cc', tidy(c.cc)], ['Bcc', tidy(c.bcc) && `${tidy(c.bcc)} (the others do not see this)`], ['Subject', c.subject || '(no subject)'], ['Files', files.map((f) => `${f.name} (${shortSize(f.size)})`).join(', ')], ['Goes', sure.at ? moment(sure.at) : '']] as const).filter(([, v]) => v).map(([k, v]) => <div key={k}><dt>{k}</dt><dd dir="auto">{v}</dd></div>)}
          </dl>
          <div className={cx('mail__sure-text', !c.text.trim() && 'd-text-tertiary')} dir="auto" tabIndex={0}>{c.text.trim() ? c.text : '(It has no text.)'}</div>
        </Dialog>
      )}
    </section>
  )
}
