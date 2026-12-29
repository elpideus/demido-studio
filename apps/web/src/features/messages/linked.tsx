/* The person's own WhatsApp, Telegram and Discord accounts, for real (DECISIONS G17 to G21, G26).

   Linking is short, as the services' own web apps make it: what to do on the phone, shown in pictures of the
   phone's own screens (made again with made-up people, guides/whatsapp-android.html), the code beside them, and
   one line on the service's terms (using one's own account from another app can go against them). Telegram needs
   an api_id and api_hash from my.telegram.org/apps (opened from here), the number, the code Telegram sends, and
   the password where there is one. Once linked, the chats are the service's own (conversation.tsx). */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowLeft, ExternalLink, Link2, QrCode, RotateCcw, Trash2, TriangleAlert } from 'lucide-react'
import { coreSend, onCoreEvent } from '@/data/core'
import { draftOf, dropDraft, setDraft, useDraft } from '@/data/drafts'
import { useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Glyph, Icon, Signal } from '@/ui'
import { useKeysHere } from '@/ui/keys'
import { WordsAccount } from './words'
import telegramSignIn from '@/assets/guides/telegram-sign-in.png'
import waMenu from '@/assets/guides/whatsapp-menu.webp'
import waDevices from '@/assets/guides/whatsapp-linked-devices.webp'
import waScan from '@/assets/guides/whatsapp-scan.webp'
import waByNumber from '@/assets/guides/whatsapp-by-number.webp'
import exampleQr from '@/assets/guides/example-qr.svg'
import { Chats } from './conversation'
import { forgetAccount, moveTo } from './outbox'
import { useStandings, type Standing } from './standing'
import type { Service } from './services'

export interface Step { kind: 'code' | 'password' | 'qr' | 'pair_code'; hint: string | null; show: string | null; problem: string | null }
export interface LinkedAccount { id: string; service: string; name: string; handle: string; state: 'linking' | 'linked' | 'gone'; step: Step | null; running: boolean; problem: string | null; connection: Standing | null; send_read: boolean; created_at: number }

const base = (id: string) => `/linked/${encodeURIComponent(id)}`
const TERMS: Record<string, string> = {
  whatsapp: 'Using WhatsApp from another app can go against its terms, and WhatsApp can ban the number.',
  telegram: 'Using Telegram from another app is allowed if the app keeps its terms; using it for AI may not be.',
  discord: 'Discord forbids using a person’s account from another app, and can close the account.',
}

const link = (body: Record<string, unknown>) => coreSend<LinkedAccount>('POST', '/linked', { understood: true, ...body })

/** The service's terms, in one line, under what links. */
const Terms = ({ service }: { service: string }) => <p className="lk__terms"><Icon icon={TriangleAlert} size="sm" />{TERMS[service]}</p>

/** A guide's picture, full size; Escape or a click closes it. */
function Enlarged({ src, alt, onClose }: { src: string; alt: string; onClose: () => void }) {
  const whole = useRef<HTMLDivElement>(null)
  useKeysHere(whole, true, (e) => { if (e.key === 'Escape') { e.preventDefault(); onClose() } })
  return <div className="wa__lightbox" ref={whole} role="dialog" aria-label={alt} onClick={onClose}><img src={src} alt={alt} /></div>
}

/** WhatsApp shows a pairing code as it is typed on the phone: two groups of four. */
const grouped = (code: string) => (/^[A-Z0-9]{8}$/i.test(code) ? `${code.slice(0, 4)}-${code.slice(4)}` : code)

/** WhatsApp: the phone's three steps in pictures, and beside them the QR code, or a code to type, by the number. */
function WhatsAppLink({ pending, onDone }: { pending: LinkedAccount | null; onDone: () => void }) {
  const [phone, setPhone] = useState('')
  const [byNumber, setByNumber] = useState(false)
  const [busy, setBusy] = useState(false)
  const [big, setBig] = useState<{ src: string; alt: string } | null>(null)
  const step = pending?.step
  const pairing = step?.kind === 'pair_code'
  const numbered = byNumber || pairing
  const start = async (number?: string) => {
    setBusy(true)
    try {
      if (pending) await coreSend('DELETE', base(pending.id))
      await link({ service: 'whatsapp', phone: number || null })
      onDone()
    } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
    setBusy(false)
  }
  // WhatsApp gave no code for the number: why, and the other way in.
  const refused = pairing && !step?.show ? step?.problem ?? null : null
  const again = () => {
    setBusy(true)
    void coreSend('DELETE', base(pending!.id)).then(() => { setByNumber(true); onDone() }, (e: Error) => toast(e.message, undefined, 'task-failed')).then(() => setBusy(false))
  }
  const toQr = () => {
    setByNumber(false)
    if (pairing) void start()
  }
  const steps: { src: string; alt: string; say: ReactNode; aside?: string }[] = [
    { src: waMenu, alt: 'WhatsApp’s chats, with the ⋮ menu open on Linked devices', say: <>In WhatsApp, tap <strong>⋮</strong>, then <strong>Linked devices</strong></>, aside: 'On iPhone: Settings, then Linked devices' },
    { src: waDevices, alt: 'WhatsApp’s Linked devices, with Link a device', say: <>Tap <strong>Link a device</strong></> },
    numbered
      ? { src: waByNumber, alt: 'WhatsApp’s camera, with Link with phone number instead', say: <>Tap <strong>Link with phone number instead</strong>, and type the code</> }
      : { src: waScan, alt: 'WhatsApp’s camera on the QR code', say: <>Point your phone at the QR code</> },
  ]
  let code: ReactNode
  if (numbered && !pairing) {
    code = (
      <form className="lk__number" onSubmit={(e) => { e.preventDefault(); void start(phone.replace(/\D/g, '')) }}>
        <label className="d-field"><span className="d-field__label">Your phone number</span>
          <input className="d-input d-input--mono" type="tel" autoFocus placeholder="+39 333 123 4567" value={phone} onChange={(e) => setPhone(e.target.value)} />
        </label>
        <Button variant="primary" type="submit" disabled={busy || phone.replace(/\D/g, '').length < 8}>{busy ? 'Asking WhatsApp…' : 'Get a code'}</Button>
      </form>
    )
  } else if (refused) {
    code = (
      <div className="lk__refused">
        <Signal level="caution">{refused}</Signal>
        <Button variant="primary" disabled={busy} onClick={toQr}><Icon icon={QrCode} />Use the QR code</Button>
        <Button variant="ghost" disabled={busy} onClick={again}><Icon icon={RotateCcw} size="sm" />Try a number again</Button>
      </div>
    )
  } else if (pairing) {
    code = step?.show ? (
      <div className="lk__pair"><span className="d-type-caption d-text-secondary">Type this on your phone</span><span className="lk__pair-code d-mono">{grouped(step.show)}</span></div>
    ) : <div className="lk__pair"><Glyph name="task-running" busy /><span className="d-text-secondary">Asking WhatsApp for a code…</span></div>
  } else if (!pending) {
    code = (
      <div className="lk__qr lk__qr--idle">
        <img src={exampleQr} alt="" />
        <Button variant="primary" disabled={busy} onClick={() => void start()}><Icon icon={Link2} />{busy ? 'Asking WhatsApp…' : 'Show the QR code'}</Button>
      </div>
    )
  } else if (step?.show) {
    code = <div className="lk__qr" role="img" aria-label="The QR code to scan" dangerouslySetInnerHTML={{ __html: step.show }} />
  } else {
    code = <div className="lk__qr lk__qr--idle"><Glyph name="task-running" busy /><span className="d-text-secondary">Asking WhatsApp…</span></div>
  }
  return (
    <section className="lk">
      <header className="lk__head">
        <h2 className="d-type-title-3">Use WhatsApp in Demido</h2>
        <p className="d-text-secondary">Demido becomes one of your phone’s linked devices, as WhatsApp Web is. Your phone keeps WhatsApp.</p>
      </header>
      <div className="lk__wa">
        <ol className="lk__phones">
          {steps.map((s, i) => (
            <li key={s.src}>
              <button type="button" className="lk__phone" onClick={() => setBig(s)} aria-label={`${s.alt}, larger`}><img src={s.src} alt={s.alt} /></button>
              <p className="lk__say"><span className="lk__n">{i + 1}</span><span><span>{s.say}</span>{s.aside && <small>{s.aside}</small>}</span></p>
            </li>
          ))}
        </ol>
        <div className="lk__code">
          {code}
          {pending?.problem && pending.problem !== refused && <Signal level="caution">{pending.problem}</Signal>}
          {refused ? null : numbered
            ? <button type="button" className="app-link" disabled={busy} onClick={toQr}>Use the QR code instead</button>
            : <button type="button" className="app-link" onClick={() => setByNumber(true)}>Link with phone number instead</button>}
        </div>
      </div>
      <Terms service="whatsapp" />
      {big && <Enlarged src={big.src} alt={big.alt} onClose={() => setBig(null)} />}
    </section>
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
      <section className="lk">
        <header className="lk__head">
          <h2 className="d-type-title-3">{password ? 'Your Telegram password' : 'The code from Telegram'}</h2>
          <p className="d-text-secondary">{password ? 'This account has two-step verification.' : <>Telegram sent it to your Telegram app, in the chat with <strong>Telegram</strong> (not by SMS).</>}</p>
        </header>
        <form className="lk__answer" onSubmit={(e) => { e.preventDefault(); void answer() }}>
          <input className={password ? 'd-input' : 'd-input d-input--mono lk__answer-code'} autoFocus type={password ? 'password' : 'text'} inputMode={password ? undefined : 'numeric'} autoComplete={password ? 'current-password' : 'one-time-code'} placeholder={password ? 'Password' : '12345'} aria-label={password ? 'Password' : 'The code'} value={code} onChange={(e) => setCode(e.target.value)} />
          <Button variant="primary" type="submit" disabled={busy || !code}>{busy ? 'Checking…' : 'Go on'}</Button>
        </form>
        {password && pending.step.hint && <p className="d-type-caption d-text-tertiary">Your hint: {pending.step.hint}</p>}
        {pending.step.problem && <Signal level="caution">{pending.step.problem}</Signal>}
      </section>
    )
  }
  const keys = apiId.trim() && apiHash.trim()
  return (
    <section className="lk">
      <header className="lk__head">
        <h2 className="d-type-title-3">Use Telegram in Demido</h2>
        <p className="d-text-secondary">Your own account, with all its chats, as in Telegram’s apps.</p>
      </header>
      <ol className="lk__steps">
        <li>
          <span className="lk__n">1</span>
          <div className="lk__step">
            <strong>Make your app keys</strong>
            <div className="lk__with-shot">
              <div className="lk__step">
                <span className="d-text-secondary">Sign in with your number (the code comes in Telegram), create an app with any name, and copy its <strong>api_id</strong> and <strong>api_hash</strong> here.</span>
                <a className="d-button d-button--primary lk__open" href="https://my.telegram.org/apps" target="_blank" rel="noreferrer noopener"><Icon icon={ExternalLink} size="sm" />Open my.telegram.org/apps</a>
              </div>
              <button type="button" className="lk__shot" onClick={() => setBig(true)} aria-label="Telegram’s sign-in page, larger"><img src={telegramSignIn} alt="Telegram’s sign-in page at my.telegram.org" /></button>
            </div>
            <div className="chr__pair">
              <label className="d-field"><span className="d-field__label">api_id</span><input className="d-input d-input--mono" inputMode="numeric" value={apiId} onChange={(e) => setApiId(e.target.value.replace(/\D/g, ''))} placeholder="1234567" /></label>
              <label className="d-field"><span className="d-field__label">api_hash</span><input className="d-input d-input--mono" type="password" autoComplete="off" value={apiHash} onChange={(e) => setApiHash(e.target.value)} placeholder="32 letters and digits" /></label>
            </div>
          </div>
        </li>
        <li>
          <span className="lk__n">2</span>
          <div className="lk__step">
            <strong>Your number</strong>
            <form className="lk__answer" onSubmit={(e) => { e.preventDefault(); if (keys && phone.trim()) void begin() }}>
              <input className="d-input d-input--mono" type="tel" placeholder="+39 333 123 4567" aria-label="Your phone number" value={phone} onChange={(e) => setPhone(e.target.value)} />
              <Button variant="primary" type="submit" disabled={busy || !keys || phone.replace(/\D/g, '').length < 8}>{busy ? 'Asking Telegram…' : 'Send me a code'}</Button>
            </form>
          </div>
        </li>
      </ol>
      <Terms service="telegram" />
      {big && <Enlarged src={telegramSignIn} alt="Telegram’s sign-in page at my.telegram.org" onClose={() => setBig(false)} />}
    </section>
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
    <section className="lk">
      <header className="lk__head">
        <h2 className="d-type-title-3">Use Discord in Demido</h2>
        <p className="d-text-secondary">In your browser, signed in at discord.com: developer tools (F12), Network, any request to <span className="d-mono">/api</span>, and copy its <strong>Authorization</strong> header.</p>
      </header>
      <form className="lk__answer" onSubmit={(e) => { e.preventDefault(); void go() }}>
        <input className="d-input d-input--mono" type="password" autoComplete="off" placeholder="Your account’s token" aria-label="Your account’s token" value={token} onChange={(e) => setToken(e.target.value)} />
        <Button variant="primary" type="submit" disabled={busy || !token.trim()}>{busy ? 'Checking…' : 'Link it'}</Button>
      </form>
      <Terms service="discord" />
    </section>
  )
}

/** An account whose link its service ended, being linked again: kept until it is, so that what was typed to its chats and
    what did not go are its own again. */
interface Relinking { id: string; handle: string; /** Those there were beside it: one more is what was linked. */ beside: string[] }
const NOT_RELINKING: Relinking | null = null

/** The person's own account on a service: linked (its chats), or the few steps to link it. */
export function YourAccount({ svc }: { svc: Service }) {
  const { data, error, again } = useRead<LinkedAccount[]>('/linked')
  useStandings('/linked', 'linked')
  const accounts = data?.filter((x) => x.service === svc.id)
  const [removing, setRemoving] = useState<LinkedAccount | null>(null)
  const [ending, setEnding] = useState<LinkedAccount | null>(null)
  const [relinking, setRelinking] = useDraft<Relinking | null>(`relink/${svc.id}`, NOT_RELINKING)
  const [elsewhere, setElsewhere] = useState(false)
  const remembered = `demido.account.${svc.id}`
  const [chosen, setChosen] = useState(() => { try { return localStorage.getItem(remembered) } catch { return null } })
  const choose = (id: string) => {
    setChosen(id)
    try { localStorage.setItem(remembered, id) } catch { /* the first is shown next time */ }
  }
  useEffect(() => {
    const offs = ['linked.added', 'linked.changed', 'linked.linked', 'linked.removed', 'linked.gone', 'linked.stopped'].map((k) => onCoreEvent(k, () => void again()))
    return () => offs.forEach((o) => o())
  }, [])
  // The same account is back, under another id: what was its own moves there.
  const back = relinking ? accounts?.find((a) => a.state === 'linked' && a.id !== relinking.id && a.handle === relinking.handle) : undefined
  useEffect(() => {
    if (!back) return
    const was = draftOf<Relinking | null>(`relink/${svc.id}`, NOT_RELINKING)
    if (!was) return
    moveTo(was.id, back.id)
    dropDraft(`relink/${svc.id}`)
    choose(back.id)
    toast(`${back.name} is linked again.`, undefined, 'task-done')
  }, [back?.id])
  const remove = async (a: LinkedAccount) => {
    setRemoving(null)
    await coreSend('DELETE', base(a.id)).then(() => { forgetAccount(a.id); toast(`${a.name} is no longer in Demido.`, undefined, 'task-done') }, (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed'))
    void again()
  }
  const linkAgain = async (a: LinkedAccount) => {
    setEnding(null)
    setDraft<Relinking | null>(`relink/${svc.id}`, NOT_RELINKING, { id: a.id, handle: a.handle, beside: (accounts ?? []).filter((x) => x.id !== a.id && x.state !== 'linking').map((x) => x.id) })
    setElsewhere(false)
    await coreSend('DELETE', base(a.id)).catch((e: Error) => { setRelinking(null); toast(`Not begun. ${e.message}`, undefined, 'task-failed') })
    void again()
  }
  // Not read is not "none linked": the way to link one is shown only when the core says so.
  if (!accounts && error) return <Signal level="caution" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>Your account was not read. {error}</Signal>
  if (!accounts) return <p className="app-empty"><Glyph name="task-running" busy /> Reading…</p>
  const all = accounts.filter((a) => a.state !== 'linking')
  const linking = relinking && !back && !elsewhere && all.every((a) => relinking.beside.includes(a.id))
  const linked = linking ? undefined : all.find((a) => a.id === chosen) ?? all[0]
  const pending = accounts.find((a) => a.state === 'linking') ?? null
  return (
    <>
      {linked ? <WordsAccount.Provider value={linked.id}><Chats key={linked.id} account={linked} accounts={all} svc={svc} onRemove={() => setRemoving(linked)} onAccount={choose} onLinkAgain={() => setEnding(linked)} /></WordsAccount.Provider> : (
        <div className="app-page"><div className={`app-page__inner lk__page${svc.id === 'whatsapp' ? '' : ' app-page__inner--narrow'}`}>
          {all.length > 0 && <div><Button size="sm" variant="ghost" onClick={() => setElsewhere(true)}><Icon icon={ArrowLeft} size="sm" />Back to your other {svc.name} {all.length > 1 ? 'accounts' : 'account'}</Button></div>}
          {svc.id === 'whatsapp' && <WhatsAppLink pending={pending} onDone={() => void again()} />}
          {svc.id === 'telegram' && <TelegramLink pending={pending} onDone={() => void again()} />}
          {svc.id === 'discord' && <DiscordLink onDone={() => void again()} />}
          {pending && <div><Button size="sm" variant="ghost" onClick={() => void remove(pending)}><Icon icon={Trash2} size="sm" />Start over</Button></div>}
        </div></div>
      )}
      {removing && <Dialog open onOpenChange={(o) => !o && setRemoving(null)} title={`Remove ${removing.name} from Demido?`} text={svc.id === 'discord' ? 'Demido forgets its token and what it kept. Change your Discord password to end the token.' : `Demido signs out at ${svc.name} and forgets what it kept. Nothing is deleted at ${svc.name}.`}
        actions={<><Button onClick={() => setRemoving(null)}>Cancel</Button><Button variant="danger" onClick={() => void remove(removing)}>Remove</Button></>} />}
      {ending && <Dialog open onOpenChange={(o) => !o && setEnding(null)} title={`Link ${ending.name} again?`} text={`Demido lets go of the old link and of the messages it kept, and ${svc.name} gives your chats again once it is linked. Nothing is deleted at ${svc.name}, and what you wrote and did not send stays.`}
        actions={<><Button onClick={() => setEnding(null)}>Cancel</Button><Button variant="primary" onClick={() => void linkAgain(ending)}>Link again</Button></>} />}
    </>
  )
}
