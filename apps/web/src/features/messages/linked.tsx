/* The person's own WhatsApp, Telegram and Discord accounts, for real (DECISIONS G17 to G21, G26).

   Linking is short, as the services' own web apps make it: one line of warning (using one's own account from
   another app can go against the service's terms), then the step it needs, with a picture where one helps.
   WhatsApp shows its QR code at once, beside the three steps on the phone, as WhatsApp Web does. Telegram needs
   an api_id and api_hash from my.telegram.org/apps (opened from here), the number, the code Telegram sends, and
   the password where there is one. Once linked, the chats are the service's own (conversation.tsx). */
import { useEffect, useState } from 'react'
import { ExternalLink, Link2, Smartphone, Trash2 } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { toast } from '@/data/store'
import { Button, Dialog, Glyph, Icon, Signal } from '@/ui'
import telegramSignIn from '@/assets/guides/telegram-sign-in.png'
import { Chats } from './conversation'
import type { Service } from './data'

export interface Step { kind: 'code' | 'password' | 'qr' | 'pair_code'; hint: string | null; show: string | null; problem: string | null }
export interface LinkedAccount { id: string; service: string; name: string; handle: string; state: 'linking' | 'linked' | 'gone'; step: Step | null; running: boolean; problem: string | null; send_read: boolean; created_at: number }

const base = (id: string) => `/linked/${encodeURIComponent(id)}`
const TERMS: Record<string, string> = {
  whatsapp: 'Using WhatsApp from another app can go against its terms, and WhatsApp can ban the number.',
  telegram: 'Using Telegram from another app is allowed if the app keeps its terms; using it for AI may not be.',
  discord: 'Discord forbids using a person’s account from another app, and can close the account.',
}

const link = (body: Record<string, unknown>) => coreSend<LinkedAccount>('POST', '/linked', { understood: true, ...body })

/** WhatsApp: the QR code at once, beside the phone's three steps; or a code to type, by the number. */
function WhatsAppLink({ pending, onDone }: { pending: LinkedAccount | null; onDone: () => void }) {
  const [phone, setPhone] = useState('')
  const [byNumber, setByNumber] = useState(false)
  const [busy, setBusy] = useState(false)
  const start = async (number?: string) => {
    setBusy(true)
    try {
      if (pending) await coreSend('DELETE', base(pending.id))
      await link({ service: 'whatsapp', phone: number || null })
      onDone()
    } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
    setBusy(false)
  }
  const step = pending?.step
  return (
    <div className="lk lk--wa">
      <div className="lk__steps">
        <h2 className="d-type-title-3">Use WhatsApp in Demido</h2>
        <ol className="lk__list">
          <li><span>1</span>Open WhatsApp on your phone</li>
          <li><span>2</span>Tap <strong>Menu ⋮</strong> on Android, or <strong>Settings</strong> on iPhone, then <strong>Linked devices</strong></li>
          <li><span>3</span>Tap <strong>Link a device</strong>{step?.kind === 'pair_code' ? <>, then <strong>Link with phone number instead</strong>, and type the code</> : <>, and point your phone at the code</>}</li>
        </ol>
        {!byNumber && step?.kind !== 'pair_code' && <button type="button" className="app-link" onClick={() => setByNumber(true)}>Link with phone number instead</button>}
        {(byNumber || step?.kind === 'pair_code') && (
          <form className="app-row" onSubmit={(e) => { e.preventDefault(); void start(phone.replace(/\D/g, '')) }}>
            <input className="d-input d-input--mono" type="tel" autoFocus placeholder="+39 333 123 4567" aria-label="Your phone number" value={phone} onChange={(e) => setPhone(e.target.value)} />
            <Button variant="primary" type="submit" disabled={busy || phone.replace(/\D/g, '').length < 8}>Get a code</Button>
          </form>
        )}
        <p className="lk__terms">{TERMS.whatsapp}</p>
      </div>
      <div className="lk__code">
        {!pending ? (
          <Button variant="primary" disabled={busy} onClick={() => void start()}><Icon icon={Link2} />{busy ? 'Asking WhatsApp…' : 'Show the QR code'}</Button>
        ) : step?.kind === 'pair_code' ? (
          step.show ? <p className="lk__pair d-mono">{step.show}</p> : <p className="app-empty"><Glyph name="task-running" busy /> Asking WhatsApp for a code…</p>
        ) : step?.show ? (
          <div className="lk__qr" dangerouslySetInnerHTML={{ __html: step.show }} />
        ) : (
          <p className="app-empty"><Glyph name="task-running" busy /> {pending.problem ?? 'Asking WhatsApp for a QR code…'}</p>
        )}
        {pending?.problem && <Signal level="caution">{pending.problem}</Signal>}
      </div>
    </div>
  )
}

/** Telegram: the keys from my.telegram.org/apps, the number, then the code Telegram sends and the password. */
function TelegramLink({ pending, onDone }: { pending: LinkedAccount | null; onDone: () => void }) {
  const [apiId, setApiId] = useState('')
  const [apiHash, setApiHash] = useState('')
  const [phone, setPhone] = useState('')
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState(false)
  const [big, setBig] = useState(false)
  const begin = async () => {
    setBusy(true)
    try {
      await link({ service: 'telegram', api_id: Number(apiId), api_hash: apiHash.trim(), phone: phone.trim() })
      onDone()
    } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
    setBusy(false)
  }
  const answer = async () => {
    if (!pending?.step) return
    setBusy(true)
    try {
      await coreSend('POST', `${base(pending.id)}/answer`, pending.step.kind === 'password' ? { password: code } : { code: code.trim() })
      setCode('')
    } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
    setBusy(false)
  }
  if (pending?.step) {
    const password = pending.step.kind === 'password'
    return (
      <div className="lk">
        <h2 className="d-type-title-3">{password ? 'Your Telegram password' : 'The code from Telegram'}</h2>
        <p className="d-text-secondary">{password ? 'This account has two-step verification.' : <>Telegram sent it to your Telegram app, in the chat with <strong>Telegram</strong> (not by SMS).</>}</p>
        <form className="app-row" onSubmit={(e) => { e.preventDefault(); void answer() }}>
          <input className={password ? 'd-input' : 'd-input d-input--mono lk__answer'} style={password ? { maxWidth: '20rem' } : undefined} autoFocus type={password ? 'password' : 'text'} inputMode={password ? undefined : 'numeric'} autoComplete={password ? 'current-password' : 'one-time-code'} placeholder={password ? 'Password' : '12345'} value={code} onChange={(e) => setCode(e.target.value)} />
          <Button variant="primary" type="submit" disabled={busy || !code}>{busy ? 'Checking…' : 'Go on'}</Button>
        </form>
        {password && pending.step.hint && <p className="d-type-caption d-text-tertiary">Your hint: {pending.step.hint}</p>}
        {pending.step.problem && <Signal level="caution">{pending.step.problem}</Signal>}
      </div>
    )
  }
  const keys = apiId.trim() && apiHash.trim()
  return (
    <div className="lk">
      <h2 className="d-type-title-3">Use Telegram in Demido</h2>
      <ol className="lk__steps-v">
        <li>
          <strong>Get your app keys</strong>
          <div className="lk__with-shot">
            <div className="app-stack" style={{ gap: 'var(--d-space-8)' }}>
              <a className="d-button d-button--primary" href="https://my.telegram.org/apps" target="_blank" rel="noreferrer noopener"><Icon icon={ExternalLink} size="sm" />Open my.telegram.org/apps</a>
              <span className="d-text-secondary">Sign in with your number (the code comes in Telegram). Create an app with any name, such as Demido, and copy its <strong>api_id</strong> and <strong>api_hash</strong> here.</span>
            </div>
            <button type="button" className="lk__shot" onClick={() => setBig(true)} aria-label="The sign-in page, larger"><img src={telegramSignIn} alt="Telegram’s sign-in page at my.telegram.org" /></button>
          </div>
          <div className="chr__pair">
            <label className="d-field"><span className="d-field__label">api_id</span><input className="d-input d-input--mono" inputMode="numeric" value={apiId} onChange={(e) => setApiId(e.target.value.replace(/\D/g, ''))} placeholder="1234567" /></label>
            <label className="d-field"><span className="d-field__label">api_hash</span><input className="d-input d-input--mono" type="password" autoComplete="off" value={apiHash} onChange={(e) => setApiHash(e.target.value)} placeholder="32 letters and digits" /></label>
          </div>
        </li>
        <li>
          <strong>Your number</strong>
          <form className="app-row" onSubmit={(e) => { e.preventDefault(); if (keys && phone.trim()) void begin() }}>
            <input className="d-input d-input--mono" type="tel" placeholder="+39 333 123 4567" aria-label="Your phone number" value={phone} onChange={(e) => setPhone(e.target.value)} />
            <Button variant="primary" type="submit" disabled={busy || !keys || phone.replace(/\D/g, '').length < 8}>{busy ? 'Asking Telegram…' : 'Send me a code'}</Button>
          </form>
        </li>
      </ol>
      <p className="lk__terms">{TERMS.telegram}</p>
      {big && <div className="wa__lightbox" role="dialog" aria-label="The sign-in page" onClick={() => setBig(false)}><img src={telegramSignIn} alt="" /></div>}
    </div>
  )
}

/** Discord: the account's token, from the browser where the person is signed in. */
function DiscordLink({ onDone }: { onDone: () => void }) {
  const [token, setToken] = useState('')
  const [busy, setBusy] = useState(false)
  const go = async () => {
    setBusy(true)
    try {
      await link({ service: 'discord', token })
      onDone()
    } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
    setBusy(false)
  }
  return (
    <div className="lk">
      <h2 className="d-type-title-3">Use Discord in Demido</h2>
      <p className="d-text-secondary">In your browser, signed in at discord.com: developer tools (F12), Network, any request to <span className="d-mono">/api</span>, and copy its <strong>Authorization</strong> header.</p>
      <form className="app-row" onSubmit={(e) => { e.preventDefault(); void go() }}>
        <input className="d-input d-input--mono" type="password" autoComplete="off" placeholder="Your account’s token" aria-label="Your account’s token" value={token} onChange={(e) => setToken(e.target.value)} />
        <Button variant="primary" type="submit" disabled={busy || !token.trim()}>{busy ? 'Checking…' : 'Link it'}</Button>
      </form>
      <p className="lk__terms">{TERMS.discord}</p>
    </div>
  )
}

/** The person's own account on a service: linked (its chats), or the few steps to link it. */
export function YourAccount({ svc }: { svc: Service }) {
  const [accounts, setAccounts] = useState<LinkedAccount[] | null>(null)
  const [removing, setRemoving] = useState<LinkedAccount | null>(null)
  const read = () => coreGet<LinkedAccount[]>('/linked').then((a) => setAccounts(a.filter((x) => x.service === svc.id)), () => setAccounts([]))
  useEffect(() => {
    void read()
    const offs = ['linked.added', 'linked.changed', 'linked.linked', 'linked.removed', 'linked.gone', 'linked.stopped'].map((k) => onCoreEvent(k, () => void read()))
    return () => offs.forEach((o) => o())
  }, [svc.id])
  const remove = async (a: LinkedAccount) => {
    setRemoving(null)
    await coreSend('DELETE', base(a.id)).then(() => toast(`${a.name} is no longer in Demido.`, undefined, 'task-done'), (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed'))
    void read()
  }
  if (!accounts) return <p className="app-empty"><Glyph name="task-running" busy /> Reading…</p>
  const linked = accounts.find((a) => a.state !== 'linking')
  const pending = accounts.find((a) => a.state === 'linking') ?? null
  return (
    <>
      {linked ? <Chats key={linked.id} account={linked} svc={svc} onRemove={() => setRemoving(linked)} /> : (
        <div className="app-page"><div className="app-page__inner app-page__inner--narrow lk__page">
          {svc.id === 'whatsapp' && <WhatsAppLink pending={pending} onDone={() => void read()} />}
          {svc.id === 'telegram' && <TelegramLink pending={pending} onDone={() => void read()} />}
          {svc.id === 'discord' && <DiscordLink onDone={() => void read()} />}
          {pending && <div><Button size="sm" variant="ghost" onClick={() => void remove(pending)}><Icon icon={Trash2} size="sm" />Start over</Button></div>}
          {svc.id === 'whatsapp' && !pending && <p className="d-type-caption d-text-tertiary lk__hint"><Icon icon={Smartphone} size="sm" />Your phone keeps WhatsApp; Demido becomes one of its linked devices, like WhatsApp Web.</p>}
        </div></div>
      )}
      {removing && <Dialog open onOpenChange={(o) => !o && setRemoving(null)} title={`Remove ${removing.name} from Demido?`} text={svc.id === 'discord' ? 'Demido forgets its token and what it kept. Change your Discord password to end the token.' : `Demido signs out at ${svc.name} and forgets what it kept. Nothing is deleted at ${svc.name}.`}
        actions={<><Button onClick={() => setRemoving(null)}>Cancel</Button><Button variant="danger" onClick={() => void remove(removing)}>Remove</Button></>} />}
    </>
  )
}
