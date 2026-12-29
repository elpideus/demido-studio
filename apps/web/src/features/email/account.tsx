/* Adding a mail account (DECISIONS Y3, Y5): who runs it, and what that one needs. Its servers are filled in where they are
   known. Demido signs in before it keeps anything. */
import { useState } from 'react'
import { ChevronDown } from 'lucide-react'
import { coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Segmented, Select, Signal } from '@/ui'
import type { Account } from './compose'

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

export function AddAccount({ onClose, onAdded }: { onClose: () => void; onAdded: (a: Account) => void }) {
  const [picked, setPicked] = useState<string | null>(null)
  const [incoming, setIncoming] = useState<'imap' | 'pop3'>('imap')
  const [address, setAddress] = useState('')
  const [password, setPassword] = useState('')
  const [imap, setImap] = useState('')
  const [smtp, setSmtp] = useState('')
  const [label, setLabel] = useState('')
  const [username, setUsername] = useState('')
  const [more, setMore] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  // Who it is follows from the address, until the person says otherwise.
  const kind = picked ?? Object.keys(KNOWN).find((k) => KNOWN[k]!.of.test(address.trim())) ?? (address.includes('@') && address.includes('.', address.indexOf('@')) ? 'other' : 'gmail')
  const who = KNOWN[kind]!, other = kind === 'other', domain = address.split('@')[1]?.trim() || 'example.com'
  const hostPort = (s: string, port: number): [string, number] => { const [h, p] = s.trim().split(':'); return [h ?? '', Number(p) || port] }
  const ready = address.trim() && password && (!other || (imap.trim() && smtp.trim()))
  const add = async () => {
    if (!ready || busy) return
    setBusy(true); setProblem(null)
    const [imapHost, imapPort] = hostPort(who.imap ?? imap, other && incoming === 'pop3' ? 995 : 993)
    const [smtpHost, smtpPort] = hostPort(who.smtp ?? smtp, 465)
    const extra = { ...(label.trim() ? { label: label.trim() } : {}), ...(username.trim() ? { username: username.trim() } : {}) }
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
      <form className="mail__add" onSubmit={(e) => { e.preventDefault(); void add() }}>
        <div className="mail__add-two">
          <label className="d-field"><span className="d-field__label">Address</span><input className="d-input" type="email" autoFocus placeholder="you@example.com" value={address} onChange={(e) => setAddress(e.target.value)} /></label>
          <div className="d-field"><span className="d-field__label">Who runs it</span><Select label="Who runs it" value={kind} onChange={setPicked} options={Object.entries(KNOWN).map(([value, w]) => ({ value, label: value === 'other' ? 'Another (IMAP or POP3)' : w.label }))} /></div>
        </div>
        {MICROSOFT.test(address) && <Signal level="caution">Outlook.com, Hotmail and Microsoft 365 let other programs in only through Microsoft’s own sign-in, which Demido does not have. This account cannot be added.</Signal>}
        {other && (
          <>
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
        <button type="button" className="mail__more" aria-expanded={more} onClick={() => setMore(!more)}><Icon icon={ChevronDown} size="sm" />A name for it, and another sign-in name</button>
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
