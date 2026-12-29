/* The accounts at a provider: keys of an API, sign-ins of a program. One is the default; a session can name another. A key is
   given once and never shown again, here or anywhere: only its last four characters. */
import { useEffect, useState } from 'react'
import { Ellipsis, KeyRound, LogIn, PenLine, Star, Trash2 } from 'lucide-react'
import { addAccount, changeAccount, dollars, readAccount, removeAccount, replaceKey, signIn, type Account, type PlanLimit, type ProviderAccount, type ProviderView } from '@/data/providers'
import { Button, ContextMenu, Dialog, Icon, Menu, Signal, type MenuEntry } from '@/ui'
import { isSend } from '@/ui/keys'
import { Meter, plainAddress } from './parts'

/** What the account dialog does: adds one, gives one another key, or renames one. */
export type Editing = { mode: 'add' } | { mode: 'key'; account: ProviderAccount } | { mode: 'rename'; account: ProviderAccount }

export function AccountDialog({ p, editing, where, onClose }: { p: ProviderView; editing: Editing; where: string; onClose: () => void }) {
  const program = p.kind === 'program'
  const named = editing.mode === 'add' ? '' : editing.account.label
  const [label, setLabel] = useState(editing.mode === 'rename' ? named : '')
  const [value, setValue] = useState('')
  const [saving, setSaving] = useState(false)
  const wantsKey = !program && editing.mode !== 'rename'
  const wantsLabel = editing.mode !== 'key'
  const ready = (!wantsKey || value.trim() !== '') && (editing.mode !== 'rename' || label.trim() !== '')
  const save = async () => {
    if (!ready || saving) return
    setSaving(true)
    let done: boolean
    if (editing.mode === 'add') {
      const added = await addAccount(p.id, label, program ? undefined : value.trim())
      // A Claude Code account is signed in at once, on Anthropic's page.
      if (added && program) await signIn(p.id, added.id)
      done = added !== null
    } else if (editing.mode === 'key') {
      done = await replaceKey(p.id, editing.account.id, value.trim())
    } else {
      done = await changeAccount(p.id, editing.account.id, { label: label.trim() })
    }
    setSaving(false)
    if (done) onClose()
  }
  const title = editing.mode === 'rename' ? `Rename ${named}` : editing.mode === 'key' ? `Replace the key of ${named}` : program ? `Add a ${p.name} account` : p.accounts.length ? `Add another ${p.name} key` : `Add your ${p.name} key`
  const text = editing.mode === 'rename'
    ? 'A name of your own, to tell your accounts apart.'
    : program
      ? <>Each account signs in on Anthropic’s own page and keeps its login in a profile of its own, apart from your other accounts and from any Claude Code of your own. Demido never sees or keeps a login.</>
      : <>{where} It is never shown again: only its last four characters. It is sent only to {p.name}.</>
  const action = editing.mode === 'rename' ? 'Rename' : program ? 'Add and sign in' : 'Keep the key'
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!ready || saving} onClick={() => void save()}>{saving ? 'A moment…' : action}</Button></>}>
      {/* Two fields and no button of its own: Enter is caught here, as a form would only for one field. */}
      <form className="prov-form" onSubmit={(e) => { e.preventDefault(); void save() }} onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); void save() } }}>
        {wantsKey && (
          <label className="d-field">
            <span className="d-field__label">API key</span>
            <input className="d-input d-input--mono" type="password" autoComplete="off" spellCheck={false} autoFocus placeholder="Paste the key" value={value} onChange={(e) => setValue(e.target.value)} />
            <span className="d-field__help">No key yet? Get one at <a href={p.keys_at} target="_blank" rel="noreferrer noopener">{plainAddress(p.keys_at)}</a>. {p.name} bills it, not Demido.</span>
          </label>
        )}
        {wantsLabel && (
          <label className="d-field">
            <span className="d-field__label">Name</span>
            <input className="d-input" maxLength={40} autoFocus={!wantsKey} placeholder={editing.mode === 'rename' ? undefined : 'Work, Personal…'} value={label} onChange={(e) => setLabel(e.target.value)} />
            {editing.mode === 'add' && <span className="d-field__help">To tell this account from your others. Left empty, it is numbered.</span>}
          </label>
        )}
      </form>
    </Dialog>
  )
}

/** What each provider last said of an account, while the window is open: shown at once, and asked again. */
const told = new Map<string, Account>()

/** What a provider itself says about one account, asked when its page opens. `withNote`: say once what it does not say. */
function AccountLines({ p, a, withNote }: { p: ProviderView; a: ProviderAccount; withNote: boolean }) {
  const keyed = a.key?.added_at, id = `${p.id}/${a.id}/${keyed}`
  const [account, setAccount] = useState<Account | null>(() => told.get(id) ?? null)
  const [error, setError] = useState<string | null>(null)
  const [turn, setTurn] = useState(0)
  useEffect(() => {
    if (!keyed) return
    let alive = true
    setError(null)
    readAccount(p.id, a.id).then((r) => { told.set(id, r); if (alive) setAccount(r) }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [p.id, a.id, id, keyed, turn])
  if (!keyed) return null
  if (error) return <Signal level="caution" actions={<Button size="sm" onClick={() => setTurn((n) => n + 1)}>Ask again</Button>}>{p.name} did not say what this key has spent. {error}</Signal>
  // Its room is kept while the provider is asked, so that nothing below moves when it answers.
  if (!account && withNote) return <p className="prov-note prov-note--asked" data-figures={p.id === 'openrouter' ? '' : undefined} role="status">Asking {p.name}…</p>
  if (!account || (!account.lines.length && !(withNote && account.note))) return null
  return (
    <>
      {account.lines.length > 0 && <p className="prov-note">{p.name} says of this key:</p>}
      {account.lines.map((l) => <Meter key={l.label} label={l.label} used={l.used} limit={l.limit} unit={l.unit === '$' ? '$' : ` ${l.unit}`.trimEnd()} note={l.reset ?? undefined} />)}
      {withNote && account.note && <p className="prov-note">{account.note}</p>}
    </>
  )
}

/** A program's plan limit, as it said it: how much is used, and when it starts again. */
function Plan({ plan }: { plan: PlanLimit }) {
  const at = (when: number, day = false) => new Date(when).toLocaleString('en-GB', { weekday: day ? 'short' : undefined, hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
  const resets = plan.resets_at ? at(plan.resets_at, true) : null
  return (
    <>
      {plan.used !== null
        ? <Meter label={`Its plan’s limit, as Claude Code said at ${at(plan.said_at)}`} used={Math.round(plan.used * 100)} limit={100} unit="%" note={resets ? `starts again ${resets}` : undefined} />
        : <p className="prov-note">Claude Code said at {at(plan.said_at)} that this plan’s limit is {plan.status === 'rejected' ? 'reached' : plan.status === 'allowed_warning' ? 'nearly reached' : 'not reached'}{resets ? `; it starts again ${resets}` : ''}.</p>}
      {plan.status === 'rejected' && <Signal level="caution">This plan’s limit is reached. Claude Code answers again when it starts again, with usage credits if you turned those on with Anthropic, or with another of your accounts.</Signal>}
    </>
  )
}

/** Claude Code's own sign-in for one account, on Anthropic's page. Demido starts it and never sees the login. */
function SignInPart({ p, a }: { p: ProviderView; a: ProviderAccount }) {
  const s = a.signing
  if ((!s || s.state === 'done') && a.signed_in !== 'not signed in') return null
  const command = a.sign_in_command && <span className="prov-command">If Anthropic’s page shows a code to paste, sign in from a terminal instead: <code>{a.sign_in_command}</code></span>
  if (s?.state === 'started')
    return (
      <Signal level="note">
        Anthropic’s sign-in page opened in your browser. Sign in there with the account for {a.label}; Claude Code keeps the login in this account’s own profile, and Demido never sees it.
        {s.url && <span className="prov-command">No page opened? <a href={s.url} target="_blank" rel="noreferrer noopener">Open Anthropic’s sign-in page</a>.</span>}
        {command}
      </Signal>
    )
  if (s?.state === 'failed') return <Signal level="caution" actions={<Button size="sm" onClick={() => void signIn(p.id, a.id)}>Try again</Button>}>The sign-in did not finish. {s.said}{command}</Signal>
  return <div><Button size="sm" variant="primary" onClick={() => void signIn(p.id, a.id)}>Sign in to Claude</Button></div>
}

/** One account: whether it is the default, its name, what it holds and cost, and what can be done with it. */
function AccountRow({ p, a, first, onEdit, onDelete }: { p: ProviderView; a: ProviderAccount; first: boolean; onEdit: (e: Editing) => void; onDelete: () => void }) {
  const program = p.kind === 'program'
  const others = p.accounts.length > 1
  const state = program
    ? (!a.signed_in ? 'Not looked at yet' : a.signed_in === 'not signed in' ? 'Not signed in yet' : `Signed in ${a.signed_in}`)
    : a.key ? `…${a.key.ends_with} · ${a.key.kept_in === 'keyring' ? 'in the system keyring' : a.key.kept_in === 'locked' ? 'in the locked file' : 'in a file only your user can read'}` : 'Its key is missing: replace it'
  const items: MenuEntry[] = [
    ...(others ? [{ label: 'Use it unless a session names another', lead: <Icon icon={Star} size="sm" />, checked: a.is_default, disabled: a.is_default, onSelect: () => void changeAccount(p.id, a.id, { default: true }) } as MenuEntry] : []),
    { label: 'Rename…', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => onEdit({ mode: 'rename', account: a }) },
    program ? { label: 'Sign in again', hint: 'on Anthropic’s page', lead: <Icon icon={LogIn} size="sm" />, onSelect: () => void signIn(p.id, a.id) } : { label: 'Replace the key…', lead: <Icon icon={KeyRound} size="sm" />, onSelect: () => onEdit({ mode: 'key', account: a }) },
    { kind: 'sep' },
    { label: program ? 'Delete the account…' : 'Delete the key…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: onDelete },
  ]
  return (
    <ContextMenu items={items}>
      <li className="prov-account">
        <label className="prov-account__who">
          {others && <input className="d-radio" type="radio" name={`default-${p.id}`} checked={a.is_default} onChange={() => void changeAccount(p.id, a.id, { default: true })} aria-label={`${a.label}: the default`} />}
          <span className="prov-account__text"><span><b dir="auto">{a.label}</b>{a.is_default && others && <span className="d-badge">Default</span>}</span><small>{state}</small></span>
        </label>
        <span className="prov-account__cost" title={program ? `As ${p.name} said it` : 'As Demido counted it'}>{a.spent_usd > 0 ? dollars(a.spent_usd) : 'Nothing spent'}</span>
        <Menu align="end" items={items} trigger={<Button variant="ghost" size="sm" iconOnly aria-label={`More for ${a.label}`}><Icon icon={Ellipsis} size="sm" /></Button>} />
        <div className="prov-account__more">
          {program ? <SignInPart p={p} a={a} /> : <AccountLines p={p} a={a} withNote={first} />}
          {a.plan && <Plan plan={a.plan} />}
        </div>
      </li>
    </ContextMenu>
  )
}

export function Accounts({ p, onEdit }: { p: ProviderView; onEdit: (e: Editing) => void }) {
  const [gone, setGone] = useState<ProviderAccount | null>(null)
  const program = p.kind === 'program', others = p.accounts.length > 1
  return (
    <>
      <ul className="d-settings prov-list">{p.accounts.map((a, i) => <AccountRow key={a.id} p={p} a={a} first={i === 0} onEdit={onEdit} onDelete={() => setGone(a)} />)}</ul>
      {gone && (
        <Dialog open onOpenChange={(o) => !o && setGone(null)} title={program ? `Delete ${gone.label}?` : `Delete the key of ${gone.label}?`}
          text={program
            ? <>It is signed out and its profile is deleted: its login, its settings and Claude Code’s history of its sessions. Sessions that used it use the default account from then on.</>
            : <>It is deleted from {gone.key?.kept_in === 'keyring' ? 'the system keyring' : 'its file'}. Sessions that used it use the default account from then on{others ? '' : `; with no key left, sessions with ${p.name} models stop until you add one`}. The key itself still works at {p.name}: revoke it there if it should not.</>}
          actions={<><Button onClick={() => setGone(null)}>Keep it</Button><Button variant="danger" onClick={() => { const a = gone; setGone(null); void removeAccount(p.id, a) }}>{program ? 'Delete the account' : 'Delete the key'}</Button></>} />
      )}
    </>
  )
}
