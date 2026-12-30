/* Adding a mail account (DECISIONS Y3, Y5): who runs it, and what that one needs. Its servers are filled in where they are
   known, and else looked for (Y34). Demido signs in before it keeps anything. And what is changed about one later (Y21): what it is called, how the
   person signs, whether models use it, a new password. */
import { useState } from 'react'
import { ChevronDown, Plane, Trash2 } from 'lucide-react'
import { coreSend } from '@/data/core'
import { refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Segmented, Select, Signal } from '@/ui'
import { ago } from '@/ui/format'
import type { Account } from './compose'
import { base } from './words'

interface Who { label: string; of: RegExp; imap?: string; smtp?: string; page?: string; how?: string }
/** Those whose servers are known, by the end of the address. `page`: where the password for other programs is made. */
const KNOWN: Record<string, Who> = {
  gmail: { label: 'Gmail', of: /@(gmail|googlemail)\.com$/i, page: 'https://myaccount.google.com/apppasswords', how: 'Made in your Google account under Security, with 2-Step Verification on. Not your Google password.' },
  icloud: { label: 'iCloud', of: /@(icloud|me|mac)\.com$/i, imap: 'imap.mail.me.com:993', smtp: 'smtp.mail.me.com:587', page: 'https://account.apple.com', how: 'An app-specific password, made in your Apple Account under Sign-In and Security. Not your Apple password.' },
  yahoo: { label: 'Yahoo', of: /@(yahoo|ymail|rocketmail)\./i, imap: 'imap.mail.yahoo.com:993', smtp: 'smtp.mail.yahoo.com:465', page: 'https://login.yahoo.com/account/security', how: 'An app password, made in your Yahoo account under Security. Not your Yahoo password.' },
  fastmail: { label: 'Fastmail', of: /@fastmail\./i, imap: 'imap.fastmail.com:993', smtp: 'smtp.fastmail.com:465', page: 'https://app.fastmail.com/settings/security', how: 'An app password for mail, made in Fastmail’s settings under Privacy & Security.' },
  gmx: { label: 'GMX', of: /@gmx\./i, imap: 'imap.gmx.net:993', smtp: 'mail.gmx.net:587', how: 'Your GMX password. First allow POP3 and IMAP in GMX’s own settings, under Email.' },
  other: { label: 'Another', of: /$^/ },
}
/** Microsoft's own mail takes no password from another program since 2024: only its own sign-in. */
const MICROSOFT = /@(outlook|hotmail|live|msn)\./i

/** The servers of an address, as the core found them from its domain (`name:port`). */
interface Servers { imap: string | null; pop3: string | null; smtp: string | null; username: 'address' | 'name' | null; from: 'provider' | 'list' | 'tried' | null; own_sign_in: boolean }
const FOUND = { provider: 'As the mail service itself says.', list: 'As in Thunderbird’s list of mail services.', tried: 'Found by their usual names.' } as const

export function AddAccount({ onClose, onAdded }: { onClose: () => void; onAdded: (a: Account) => void }) {
  const [picked, setPicked] = useState<string | null>(null)
  const [incoming, setIncoming] = useState<'imap' | 'pop3'>('imap')
  const [address, setAddress] = useState('')
  const [password, setPassword] = useState('')
  // `null`: not typed, so what was found stands in it.
  const [typedImap, setImap] = useState<string | null>(null)
  const [typedSmtp, setSmtp] = useState<string | null>(null)
  const [label, setLabel] = useState('')
  const [typedUsername, setUsername] = useState<string | null>(null)
  /** The domain whose servers are looked for: once its address is written, not while it is. */
  const [asked, setAsked] = useState<string | null>(null)
  const [name, setName] = useState('')
  const [more, setMore] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  // Who it is follows from the address, until the person says otherwise.
  const kind = picked ?? Object.keys(KNOWN).find((k) => KNOWN[k]!.of.test(address.trim())) ?? (address.includes('@') && address.includes('.', address.indexOf('@')) ? 'other' : 'gmail')
  const who = KNOWN[kind]!, other = kind === 'other', domain = address.split('@')[1]?.trim() || 'example.com'
  const servers = useRead<Servers>(other && asked ? `/email/servers?of=${encodeURIComponent(asked)}` : null)
  const looking = other && asked !== null && !servers.data && !servers.error, found = other && asked === domain ? servers.data : undefined
  const lookFor = () => { const d = address.split('@')[1]?.trim().toLowerCase(); if (d && /^[^\s/]+\.[^\s/.]{2,}$/.test(d)) setAsked(d) }
  const imap = typedImap ?? (incoming === 'pop3' ? found?.pop3 : found?.imap) ?? '', smtp = typedSmtp ?? found?.smtp ?? ''
  const username = typedUsername ?? (found?.username === 'name' ? address.split('@')[0]!.trim() : '')
  const hostPort = (s: string, port: number): [string, number] => { const [h, p] = s.trim().split(':'); return [h ?? '', Number(p) || port] }
  const ready = address.trim() && password && (!other || (imap.trim() && smtp.trim()))
  const add = async () => {
    if (busy) return
    if (!ready) { lookFor(); return }
    setBusy(true); setProblem(null)
    const [imapHost, imapPort] = hostPort(who.imap ?? imap, other && incoming === 'pop3' ? 995 : 993)
    const [smtpHost, smtpPort] = hostPort(who.smtp ?? smtp, 465)
    const extra = { ...(label.trim() ? { label: label.trim() } : {}), ...(username.trim() ? { username: username.trim() } : {}), ...(name.trim() ? { name: name.trim() } : {}) }
    try {
      const added = await coreSend<Account>('POST', '/email/accounts', kind === 'gmail'
        ? { address: address.trim(), preset: 'gmail', password, ...extra }
        : { address: address.trim(), preset: 'other', incoming: other ? incoming : 'imap', password, imap_host: imapHost, imap_port: imapPort, smtp_host: smtpHost, smtp_port: smtpPort, ...extra })
      toast(`Added: ${added.address}. Its password is kept in ${added.password?.kept_in === 'keyring' ? 'the system keyring' : 'a file only your user can read'}.`, undefined, 'task-done')
      onAdded(added)
    } catch (e) {
      setProblem((e as Error).message)
    }
    setBusy(false)
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && !busy && onClose()} title="Add a mail account" text="Demido signs in first, and keeps the account only if that works. The password stays on this computer and is never shown again."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ready} onClick={() => void add()}>{busy ? 'Signing in…' : 'Check and add'}</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); void add() }}>
        <div className="mail__add-two">
          <label className="d-field"><span className="d-field__label">Address</span><input className="d-input" type="email" autoFocus placeholder="you@example.com" value={address} onChange={(e) => setAddress(e.target.value)} onBlur={lookFor} /></label>
          <div className="d-field"><span className="d-field__label">Who runs it</span><Select label="Who runs it" value={kind} onChange={setPicked} options={Object.entries(KNOWN).map(([value, w]) => ({ value, label: value === 'other' ? 'Another (IMAP or POP3)' : w.label }))} /></div>
        </div>
        {MICROSOFT.test(address) && <Signal level="caution">Outlook.com, Hotmail and Microsoft 365 let other programs in only through Microsoft’s own sign-in, which Demido does not have. This account cannot be added.</Signal>}
        {other && (
          <>
            {looking ? <p className="mail__asked" role="status">Looking for the servers of {asked}…</p>
              : found?.own_sign_in ? <Signal level="caution">{domain} lets other programs in only through its own sign-in page, which Demido does not have. Look in its help for an app password; without one, this account cannot be added.</Signal>
              : found?.from ? <p className="mail__asked" role="status">The servers of {domain} are filled in. {FOUND[found.from]}</p>
              : (found || (servers.error && asked === domain)) && <p className="mail__asked" role="status">The servers of {domain} were not found. The help pages of your mail service give them, often under “IMAP”.</p>}
            <Segmented label="Mail is read by" small value={incoming} onChange={setIncoming} options={[{ value: 'imap', label: 'IMAP' }, { value: 'pop3', label: 'POP3' }]} />
            <div className="mail__add-two">
              <label className="d-field"><span className="d-field__label">Server for incoming mail</span><input className="d-input d-input--mono" placeholder={incoming === 'pop3' ? `pop.${domain}:995` : `imap.${domain}:993`} value={imap} onChange={(e) => setImap(e.target.value)} />
                <span className="d-field__help">{incoming === 'pop3' ? 'Over TLS. Port 110 works too, with STLS.' : 'Over TLS. Port 143 works too, with STARTTLS.'}</span></label>
              <label className="d-field"><span className="d-field__label">Server for outgoing mail</span><input className="d-input d-input--mono" placeholder={`smtp.${domain}:465`} value={smtp} onChange={(e) => setSmtp(e.target.value)} />
                <span className="d-field__help">SMTP over TLS. Port 587 works too.</span></label>
            </div>
            {incoming === 'pop3' && <Signal level="note">POP3 has one mailbox, and nothing on the server but the messages: read and starred are kept in Demido, and deleting is for good. Reading takes nothing off the server.</Signal>}
          </>
        )}
        <label className="d-field"><span className="d-field__label">{kind === 'gmail' || (!other && who.page) ? 'App password' : 'Password'}</span><input className="d-input d-input--mono" type="password" autoComplete="off" placeholder={kind === 'gmail' ? '16 letters, as Google shows them' : undefined} value={password} onChange={(e) => setPassword(e.target.value)} />
          {who.how && <span className="d-field__help">{who.how}{who.page && <> <a href={who.page} target="_blank" rel="noreferrer noopener">Open that page</a></>}</span>}</label>
        {kind === 'gmail' && <Signal level="note">This does not work for most work and school accounts, nor with Advanced Protection. There is no “Sign in with Google” here: Google asks makers of programs a yearly fee for it.</Signal>}
        <label className="d-field"><span className="d-field__label">Your name</span><input className="d-input" autoComplete="name" placeholder="As those you write to see it" value={name} onChange={(e) => setName(e.target.value)} /></label>
        <button type="button" className="mail__more" aria-expanded={more} onClick={() => setMore(!more)}><Icon icon={ChevronDown} size="sm" />Its name here, and another sign-in name</button>
        {more && (
          <div className="mail__add-two">
            <label className="d-field"><span className="d-field__label">Its name in Demido</span><input className="d-input" placeholder="Home, Work…" value={label} onChange={(e) => setLabel(e.target.value)} /></label>
            <label className="d-field"><span className="d-field__label">Sign-in name</span><input className="d-input" autoComplete="off" placeholder="If it is not the address" value={username} onChange={(e) => setUsername(e.target.value)} /></label>
          </div>
        )}
        {problem && <Signal level="caution">{problem}</Signal>}
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}

const USED = {
  first: 'When no account is named, models use this one.',
  named: 'Models use it only when you, or what they read from you, name it.',
  never: 'No model lists it, reads it or sends from it, also not when you ask about one of its messages.',
} as const

/** What is changed about an account that is there. */
export function AccountSettings({ account, only, onClose, onAway, onRemove }: { account: Account; only: boolean; onClose: () => void; onAway: () => void; onRemove: () => void }) {
  const [a, setA] = useState({ label: account.label, name: account.name ?? '', signature: account.signature ?? '', also: account.also?.join(', ') ?? '', models: account.models ?? 'named' })
  const [password, setPassword] = useState('')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const changed = { ...(a.label.trim() !== account.label ? { label: a.label.trim() } : {}), ...(a.name.trim() !== (account.name ?? '') ? { name: a.name.trim() } : {}), ...(a.signature.trimEnd() !== (account.signature ?? '') ? { signature: a.signature.trimEnd() } : {}), ...(a.also.trim() !== (account.also?.join(', ') ?? '') ? { also: a.also.split(/[\s,;]+/).filter(Boolean) } : {}), ...(a.models !== account.models ? { models: a.models } : {}), ...(password ? { password } : {}) }
  const go = async () => {
    if (busy) return
    if (!Object.keys(changed).length) { onClose(); return }
    setBusy(true); setProblem(null)
    try { await coreSend<Account>('PUT', base(account.id), changed); refresh('/email/accounts'); onClose() } catch (e) { setProblem((e as Error).message); setBusy(false) }
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && !busy && onClose()} title={account.address}
      text={`${account.preset === 'gmail' ? 'Gmail' : `${account.incoming === 'pop3' ? 'POP3' : 'IMAP'} at ${account.imap_host}`}${account.checked_at ? `. Last looked at ${ago(account.checked_at)}` : ''}.`}
      actions={<><Button variant="ghost" disabled={busy} onClick={onRemove}><Icon icon={Trash2} size="sm" />Remove…</Button><span className="mail__gap" /><Button disabled={busy} onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !a.label.trim()} onClick={() => void go()}>{busy ? (password ? 'Signing in…' : 'Keeping…') : 'Keep'}</Button></>}>
      <form className="mail__form" onSubmit={(e) => { e.preventDefault(); void go() }}>
        {account.problem && <Signal level="caution">{account.problem}</Signal>}
        <div className="mail__add-two">
          <label className="d-field"><span className="d-field__label">Its name in Demido</span><input className="d-input" autoFocus value={a.label} onChange={(e) => setA({ ...a, label: e.target.value })} /></label>
          <label className="d-field"><span className="d-field__label">Your name</span><input className="d-input" placeholder="As those you write to see it" value={a.name} onChange={(e) => setA({ ...a, name: e.target.value })} /></label>
        </div>
        <label className="d-field"><span className="d-field__label">Signature</span><textarea className="d-input" rows={4} placeholder="Put under what you write from this account" value={a.signature} onChange={(e) => setA({ ...a, signature: e.target.value })} /></label>
        <label className="d-field"><span className="d-field__label">Other addresses</span><input className="d-input" placeholder="shop@example.com, info@example.com" value={a.also} onChange={(e) => setA({ ...a, also: e.target.value })} />
          <span className="d-field__help">Those whose mail comes here too. You can write from them, and mail to one of them is answered from it. Your mail service must let you.</span></label>
        <div className="d-field"><span className="d-field__label">Models</span><Select label="Models" value={a.models} onChange={(models) => setA({ ...a, models })} options={[{ value: 'first', label: only ? 'May use it' : 'Use it first' }, ...(only ? [] : [{ value: 'named' as const, label: 'Use it when it is named' }]), { value: 'never', label: 'Never use it' }]} />
          <span className="d-field__help">{only && a.models !== 'never' ? 'As far as Settings lets models use your mail.' : USED[a.models]}</span></div>
        <label className="d-field"><span className="d-field__label">New password</span><input className="d-input d-input--mono" type="password" autoComplete="off" placeholder="Only if you changed it at your mail service" value={password} onChange={(e) => setPassword(e.target.value)} />
          <span className="d-field__help">Demido signs in with it first, and keeps the old one if that does not work.</span></label>
        <button type="button" className="mail__more" onClick={onAway}><Icon icon={Plane} size="sm" />Answer while I am away…</button>
        {problem && <Signal level="caution">{problem}</Signal>}
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}
