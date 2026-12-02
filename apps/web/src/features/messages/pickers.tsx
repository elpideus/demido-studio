/* The small dialogs of a chat app (DECISIONS G30): forwarding a message to other chats, making a poll, and
   starting a chat with a number or a username, as the services' own apps offer them. */
import { useEffect, useMemo, useState } from 'react'
import { Plus, Search, Trash2 } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { toast } from '@/data/store'
import { Button, Dialog, Glyph, Icon, Switch } from '@/ui'

interface ChatLite { id: string; name: string; kind: string }

/** To which chats a message goes on, up to five at once, as WhatsApp allows. */
export function ForwardDialog({ chats, onForward, onClose }: { chats: ChatLite[]; onForward: (to: string[]) => Promise<void>; onClose: () => void }) {
  const [q, setQ] = useState('')
  const [to, setTo] = useState<string[]>([])
  const [busy, setBusy] = useState(false)
  const shown = useMemo(() => chats.filter((c) => !q || c.name.toLowerCase().includes(q.toLowerCase())).slice(0, 80), [chats, q])
  const go = async () => {
    setBusy(true)
    try { await onForward(to); onClose() } catch (e) { toast(`Not forwarded. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Forward to" actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!to.length || busy} onClick={() => void go()}>{busy ? 'Forwarding…' : to.length > 1 ? `Forward to ${to.length} chats` : 'Forward'}</Button></>}>
      <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" autoFocus type="search" placeholder="Search chats" value={q} onChange={(e) => setQ(e.target.value)} /></label>
      <ul className="d-list pk__list">
        {shown.map((c) => {
          const on = to.includes(c.id)
          return (
            <li key={c.id}>
              <label className="d-row d-row--compact pk__row">
                <input type="checkbox" checked={on} disabled={!on && to.length >= 5} onChange={() => setTo((t) => (on ? t.filter((x) => x !== c.id) : [...t, c.id]))} />
                <span className="d-row__text"><span className="d-row__title">{c.name}</span><span className="d-row__sub">{c.kind === 'group' ? 'Group' : c.kind === 'channel' ? 'Channel' : 'Chat'}</span></span>
              </label>
            </li>
          )
        })}
        {!shown.length && <li className="app-empty">No chat matches.</li>}
      </ul>
    </Dialog>
  )
}

/** A poll to send: a question, two answers or more (up to twelve), one to pick or several. */
export function PollDialog({ onSend, onClose }: { onSend: (poll: { question: string; options: string[]; multiple: boolean }) => Promise<void>; onClose: () => void }) {
  const [question, setQuestion] = useState('')
  const [options, setOptions] = useState(['', ''])
  const [multiple, setMultiple] = useState(false)
  const [busy, setBusy] = useState(false)
  const filled = options.map((o) => o.trim()).filter(Boolean)
  const go = async () => {
    setBusy(true)
    try { await onSend({ question: question.trim(), options: filled, multiple }); onClose() } catch (e) { toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Make a poll" actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !question.trim() || filled.length < 2} onClick={() => void go()}>{busy ? 'Sending…' : 'Send'}</Button></>}>
      <label className="d-field"><span className="d-field__label">Question</span><input className="d-input" autoFocus value={question} maxLength={255} onChange={(e) => setQuestion(e.target.value)} placeholder="Ask something" /></label>
      <div className="app-stack" style={{ gap: 'var(--d-space-8)' }}>
        <span className="d-field__label">Answers</span>
        {options.map((o, i) => (
          <div key={i} className="app-row">
            <input className="d-input" value={o} maxLength={100} placeholder={`Answer ${i + 1}`} onChange={(e) => setOptions((all) => all.map((x, j) => (j === i ? e.target.value : x)))} />
            {options.length > 2 && <Button size="sm" variant="ghost" iconOnly aria-label="Take this answer out" onClick={() => setOptions((all) => all.filter((_, j) => j !== i))}><Icon icon={Trash2} size="sm" /></Button>}
          </div>
        ))}
        {options.length < 12 && <div><Button size="sm" variant="ghost" onClick={() => setOptions((all) => [...all, ''])}><Icon icon={Plus} size="sm" />Add an answer</Button></div>}
      </div>
      <label className="app-row" style={{ gap: 'var(--d-space-8)' }}><Switch label="Let people pick several answers" checked={multiple} onChange={setMultiple} />Let people pick several answers</label>
    </Dialog>
  )
}

interface Contact { id: string; name: string; phone?: string | null; username?: string | null }

/** A chat to start: someone in the person's contacts, or anyone by their number (or, on Telegram, username). */
export function NewChatDialog({ account, service, onStarted, onClose }: { account: string; service: string; onStarted: (chat: string) => void; onClose: () => void }) {
  const [q, setQ] = useState('')
  const [contacts, setContacts] = useState<Contact[] | null>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => { void coreGet<Contact[]>(`/linked/${encodeURIComponent(account)}/contacts`).then(setContacts, () => setContacts([])) }, [account])
  const start = async (what: string) => {
    setBusy(true)
    try {
      const chat = await coreSend<{ id: string }>('POST', `/linked/${encodeURIComponent(account)}/chats`, { q: what })
      onStarted(chat.id)
      onClose()
    } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
    setBusy(false)
  }
  const shown = (contacts ?? []).filter((c) => !q || c.name.toLowerCase().includes(q.toLowerCase()) || c.phone?.replace(/\D/g, '').includes(q.replace(/\D/g, '') || '§') || c.username?.toLowerCase().includes(q.toLowerCase().replace(/^@/, ''))).slice(0, 60)
  const asNumber = /^\+?[\d\s()-]{7,}$/.test(q.trim())
  const asName = service === 'telegram' && /^@?[a-zA-Z][\w]{3,}$/.test(q.trim())
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="New chat" actions={<Button onClick={onClose}>Close</Button>}>
      <form className="app-row" onSubmit={(e) => { e.preventDefault(); if (asNumber || asName) void start(q.trim()) }}>
        <input className="d-input" autoFocus value={q} onChange={(e) => setQ(e.target.value)} placeholder={service === 'telegram' ? 'A name, @username or +number' : 'A name or +number, with its country code'} aria-label="Who" />
        <Button variant="primary" type="submit" disabled={busy || !(asNumber || asName)}>{busy ? 'Looking…' : 'Start'}</Button>
      </form>
      <ul className="d-list pk__list">
        {contacts === null && <li className="app-empty"><Glyph name="task-running" busy /> Reading your contacts…</li>}
        {shown.map((c) => (
          <li key={c.id}>
            <button type="button" className="d-row d-row--compact" onClick={() => onStarted(c.id)}>
              <span className="d-row__text"><span className="d-row__title">{c.name}</span><span className="d-row__sub">{c.username ? `@${c.username}` : c.phone ?? ''}</span></span>
            </button>
          </li>
        ))}
      </ul>
    </Dialog>
  )
}
