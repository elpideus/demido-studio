/* What is done with new mail as it comes (DECISIONS Y30): each rule says which mail, and what happens to it. Demido goes by
   them while it runs, in their order, and by all that fit. */
import { useState } from 'react'
import { Filter, Pencil, Play, Plus, Trash2 } from 'lucide-react'
import { coreSend } from '@/data/core'
import { refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Select, Signal, Skeleton, Switch, Toggle } from '@/ui'
import { ago, plural } from '@/ui/format'
import { List, Row } from '@/ui/list'
import type { Mailbox } from './mailbox'
import { calledIn, labelOf } from './words'

export interface Rule { id: string; account: string | null; from: string; to: string; subject: string; words: string; has_files: boolean; move_to: string | null; read: boolean; star: boolean; on: boolean; used: number; used_at: number | null }
const NEW: Rule = { id: '', account: null, from: '', to: '', subject: '', words: '', has_files: false, move_to: null, read: false, star: false, on: true, used: 0, used_at: null }
const PATH = '/email/rules'
const BY_ROLE: Record<string, string> = { 'role:archive': 'the archive', 'role:trash': 'the trash', 'role:junk': 'the spam' }

/** A rule in a line: which mail it is for, and what it does. */
export const forWhat = (r: Rule) => [r.from && `From ${r.from}`, r.to && `to ${r.to}`, r.subject && `about “${r.subject}”`, r.words && `with “${r.words}”`, r.has_files && 'with files'].filter(Boolean).join(', ').replace(/^./, (c) => c.toUpperCase()) || 'All mail'
export const doesWhat = (r: Rule) => [r.move_to && `goes to ${BY_ROLE[r.move_to] ?? r.move_to}`, r.read && 'is marked read', r.star && 'is starred'].filter(Boolean).join(', ').replace(/^./, (c) => c.toUpperCase()) || 'Nothing happens'

const wrong = (e: Error) => { toast(`Not done. ${e.message}`, undefined, 'task-failed') }
const keep = (r: Rule) => coreSend<Rule>('PUT', PATH, r).then((kept) => { refresh(PATH); return kept })

export function RulesDialog({ box, onClose }: { box: Mailbox; onClose: () => void }) {
  const { data: rules, error, again } = useRead<Rule[]>(PATH)
  const now = async (r: Rule) => { try { const n = await coreSend<number>('POST', `${PATH}/${encodeURIComponent(r.id)}/now`); refresh(PATH); toast(n ? `Done for ${plural(n, 'message')}.` : 'No message in the inbox is one it is for.', undefined, 'task-done') } catch (e) { wrong(e as Error) } }
  const forget = (r: Rule) => coreSend('DELETE', `${PATH}/${encodeURIComponent(r.id)}`).then(() => { refresh(PATH); toast('The rule is gone. What it did stays done.', { label: 'Undo', run: () => void keep({ ...r, id: '' }).catch(wrong) }) }, wrong)
  const edit = (rule: Partial<Rule>) => box.ask({ kind: 'rule', rule })
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Rules for new mail" text="Gone through as mail comes to an inbox, while Demido runs. A message can be one for several of them."
      actions={<><Button onClick={() => edit({})}><Icon icon={Plus} size="sm" />New rule</Button><Button variant="primary" onClick={onClose}>Done</Button></>}>
      {error && !rules ? <Signal level="caution" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>The rules could not be read. {error}</Signal>
        : !rules ? <Skeleton rows={3} />
        : !rules.length ? <Empty compact icon={Filter} title="No rules yet" text="A rule can put a shop’s offers into a folder of their own, or star what your family writes." />
        : <div className="mail__pick"><List label="Rules">{rules.map((r) => (
          <div key={r.id} className="mail__rule" data-off={r.on ? undefined : ''}>
            <Switch label={`${forWhat(r)}: on`} checked={r.on} onChange={(on) => void keep({ ...r, on }).catch(wrong)} />
            <Row title={forWhat(r)} sub={`${doesWhat(r)}${r.account ? ` · ${calledIn(box.accountOf(r.account)?.label ?? 'an account that is gone', 24)}` : ''}`} end={r.used ? <span title={`Used for ${plural(r.used, 'message')}`}>{r.used_at ? ago(r.used_at) : ''}</span> : 'not used yet'} opens={false} quiet={!r.on} onSelect={() => edit(r)} menu={[
              { label: 'Change it…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => edit(r) },
              { label: 'Do it now, with what is in the inbox', lead: <Icon icon={Play} size="sm" />, onSelect: () => void now(r) },
              { kind: 'sep' },
              { label: 'Delete the rule', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void forget(r) },
            ]} />
          </div>
        ))}</List></div>}
    </Dialog>
  )
}

export function RuleDialog({ box, rule, onClose, onKept }: { box: Mailbox; rule: Partial<Rule>; onClose: () => void; onKept: () => void }) {
  const [r, setR] = useState<Rule>({ ...NEW, ...rule })
  const [also, setAlso] = useState(!rule.id)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const set = (patch: Partial<Rule>) => setR((was) => ({ ...was, ...patch }))
  const some = [r.from, r.to, r.subject, r.words].some((w) => w.trim()) || r.has_files, does = r.move_to || r.read || r.star
  // The folders of its account; of every account, the places all have.
  const account = r.account ?? (box.accounts.length === 1 ? box.accounts[0]!.id : null)
  const folders = [{ value: '', label: 'Stays in the inbox' }, ...Object.entries({ 'role:archive': 'Archive', 'role:junk': 'Spam', 'role:trash': 'Trash' }).map(([value, label]) => ({ value, label })),
    ...(account ? box.foldersOf(account).filter((f) => !f.role).map((f) => ({ value: f.name, label: labelOf(f) })) : [])]
  const go = async () => {
    if (!some || !does || busy) return
    setBusy(true); setProblem(null)
    try {
      const kept = await keep(r)
      if (also) await coreSend('POST', `${PATH}/${encodeURIComponent(kept.id)}/now`).catch(wrong)
      refresh(PATH)
      onKept()
    } catch (e) { setProblem((e as Error).message); setBusy(false) }
  }
  const line = (label: string, key: 'from' | 'to' | 'subject' | 'words', hint: string, first = false) => <label className="d-field"><span className="d-field__label">{label}</span><input className="d-input" autoFocus={first} placeholder={hint} value={r[key]} onChange={(e) => set({ [key]: e.target.value })} /></label>
  return (
    <Dialog open wide onOpenChange={(o) => !o && !busy && onClose()} title={rule.id ? 'Change the rule' : 'New rule'} text="A message is one for it when all that you fill in is so. Several words, set off by commas, mean any of them."
      actions={<><Button disabled={busy} onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !some || !does} onClick={() => void go()}>{busy ? 'Keeping…' : 'Keep the rule'}</Button></>}>
      <form className="mail__form" onSubmit={(e) => { e.preventDefault(); void go() }}>
        <div className="mail__add-two">
          {line('From', 'from', 'shop@example.com, a name', true)}{line('To or Cc', 'to', 'team@example.com')}
          {line('Subject has', 'subject', 'invoice, receipt')}{line('Subject or first lines have', 'words', 'any words')}
        </div>
        <Toggle label="It has files" checked={r.has_files} onChange={(has_files) => set({ has_files })} />
        <div className="mail__add-two">
          {box.accounts.length > 1 && <div className="d-field"><span className="d-field__label">For mail to</span><Select label="For mail to" value={r.account ?? ''} onChange={(a) => set({ account: a || null, move_to: r.move_to?.startsWith('role:') ? r.move_to : null })} options={[{ value: '', label: 'Every account' }, ...box.accounts.map((a) => ({ value: a.id, label: calledIn(a.label) }))]} /></div>}
          <div className="d-field"><span className="d-field__label">Then it goes to</span><Select label="Then it goes to" value={r.move_to ?? ''} onChange={(to) => set({ move_to: to || null })} options={folders} /></div>
        </div>
        <div className="mail__toggles">
          <Toggle label="Mark it read" checked={r.read} onChange={(read) => set({ read })} />
          <Toggle label="Star it" checked={r.star} onChange={(star) => set({ star })} />
        </div>
        <Toggle label="Do it at once with what is in the inbox already" checked={also} onChange={setAlso} />
        {account && box.isPop(account) && r.move_to && <Signal level="note">A POP3 account has no folders: there the mail stays where it is, and only the rest is done.</Signal>}
        {problem && <Signal level="caution">{problem}</Signal>}
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}
