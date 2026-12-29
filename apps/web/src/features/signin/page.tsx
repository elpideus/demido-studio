/* Signing in (DECISIONS F24 to F28), set up and taken back: how this Demido is reached from elsewhere, the passkeys, the
   password with its code, the computers paired for the command line, and the browsers signed in, each a place at the left. */
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { useLocation, useNavigate } from 'react-router'
import { BadgeCheck, Download, FileKey, Globe, KeyRound, Laptop, LogOut, Network, Plus, RectangleEllipsis, ShieldCheck, Smartphone, Trash2, Unplug } from 'lucide-react'
import { Command } from '@/app/command'
import { showSettings } from '@/app/settings-at'
import { coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Section, SettingRow, Signal, Skeleton, coded } from '@/ui'
import { clock, longTime, plural, shortTime } from '@/ui/format'
import { List, Place } from '@/ui/list'
import { Main, Screen, Side } from '@/ui/screen'
import { Ways } from './box'
import { PasswordField } from './password'
import { useSecurity, type CodeSetUp, type Security } from './security'
import { hasPasskeys, makePasskey, passkeyProblem } from './webauthn'
import './signin.css'

type At = 'elsewhere' | 'passkeys' | 'password' | 'computers' | 'browsers'
const PLACES: { id: At; name: string; icon: typeof KeyRound }[] = [
  { id: 'elsewhere', name: 'From elsewhere', icon: Network },
  { id: 'passkeys', name: 'Passkeys', icon: KeyRound },
  { id: 'password', name: 'Password and code', icon: RectangleEllipsis },
  { id: 'computers', name: 'Paired computers', icon: Laptop },
  { id: 'browsers', name: 'Browsers', icon: Globe },
]
/** A password shorter than this is not taken by the core. */
const LEAST = 12
const PAIRS_FOR_MS = 10 * 60_000

/** Asks the core for a change, says how it went, and reads again. `false`: it was refused. */
type Act = (does: () => Promise<unknown>, said: string, problem?: (e: unknown) => string) => Promise<boolean>
interface Of { s: Security; act: Act; read: () => Promise<void> }

export function SignInPage() {
  const go = useNavigate()
  const { now: s, problem, read } = useSecurity()
  const word = useLocation().pathname.replace(/^\/?signing-in\/?/, '').replace(/\/$/, '')
  const asked = PLACES.find((p) => p.id === word)?.id
  const at = asked ?? 'elsewhere'
  const last = useRef<string>(asked ?? 'first')
  if (asked) last.current = asked
  const act: Act = async (does, said, why = (e) => (e as Error).message) => {
    let done = true
    try { await does(); toast(said, undefined, 'task-done') } catch (e) { done = false; toast(why(e), undefined, 'task-failed') }
    await read()
    return done
  }
  const end: Record<At, string | null> = {
    elsewhere: s && (s.beyond ? 'On' : 'Off'), passkeys: s && String(s.passkeys.length || ''), password: s && (s.password && s.code ? 'On' : s.password || s.code ? 'Half' : ''),
    computers: s && String(s.devices.length || ''), browsers: s && String(s.browsers.length || ''),
  }
  const of = s && { s, act, read }
  return (
    <Screen name="signin" place={last.current} start={asked ? 'main' : 'list'}>
      <Side icon={ShieldCheck} title="Signing in">
        <List label="Signing in">
          {PLACES.map((p) => <Place key={p.id} icon={p.icon} name={p.name} current={at === p.id} onSelect={() => go(`/signing-in/${p.id}`)} count={end[p.id] || undefined} />)}
        </List>
      </Side>
      {!of ? (
        <Page title={PLACES.find((p) => p.id === at)!.name}>
          {problem ? <Signal level="caution" actions={<Button size="sm" onClick={() => void read()}>Try again</Button>}>How you sign in could not be read. {problem}</Signal> : <Skeleton rows={3} lead />}
        </Page>
      ) : at === 'elsewhere' ? <Elsewhere {...of} /> : at === 'passkeys' ? <Passkeys {...of} /> : at === 'password' ? <PasswordAndCode {...of} /> : at === 'computers' ? <Computers {...of} /> : <Browsers {...of} />}
    </Screen>
  )
}

function Page({ title, sub, actions, children }: { title: string; sub?: string; actions?: ReactNode; children: ReactNode }) {
  return <Main title={title} sub={sub} actions={actions}><div className="app-page"><div className="app-page__inner app-page__inner--narrow">{children}</div></div></Main>
}

/** The core changes how one signs in only for a browser that signed in lately: said where that is not so, with the way to. */
function NotFresh({ s, read }: Pick<Of, 's' | 'read'>) {
  const [again, setAgain] = useState(false)
  if (s.fresh) return null
  const { here } = s, ways = !here.this_computer && (here.passkey || here.password)
  return (
    <>
      <Signal level="note" actions={ways ? <Button size="sm" onClick={() => setAgain(true)}>Sign in again…</Button> : undefined}>
        To change this, sign in again first: so nobody can who only finds this browser open. Then you have fifteen minutes.
        {!ways && <> {here.this_computer ? 'Run' : 'On the computer Demido runs on, run'} <Command>{here.this_computer ? 'demido open' : 'demido open --remote'}</Command> in a terminal{here.this_computer ? '.' : ', and open the link it prints here.'}</>}
      </Signal>
      {again && (
        <Dialog open onOpenChange={setAgain} title="Sign in again">
          <Ways here={here} onIn={async () => { await read(); setAgain(false); return true }} />
        </Dialog>
      )}
    </>
  )
}

/** Asks before something is taken away that has to be set up again. */
function Taking({ title, text, verb, onYes, onClose }: { title: string; text: string; verb: string; onYes: () => Promise<unknown>; onClose: () => void }) {
  const [busy, setBusy] = useState(false)
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} text={text}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="danger" disabled={busy} onClick={() => { setBusy(true); void onYes().then(onClose) }}>{verb}</Button></>} />
  )
}
/** Whether there is no other way in from elsewhere than the one that would go. */
const lastWay = (s: Security, going: 'passkey' | 'password') => (going === 'passkey' ? s.passkeys.length === 1 && !(s.password && s.code) : s.passkeys.length === 0)
const LAST_WAY = ' It is the only way in from elsewhere: after it, only this computer lets a browser in.'
const used = (made: string, created: number, last: number | null) => <><span title={longTime(created)}>{made} {shortTime(created)}</span>{last ? <span title={longTime(last)}> · last used {shortTime(last)}</span> : ' · not used yet'}</>

/* ───────── from elsewhere ───────── */

const CERTIFICATE = { lan: 'Demido’s own, for this network', acme: 'From Let’s Encrypt. Demido renews it.', files: 'Your own files' } as const

function Elsewhere({ s }: Of) {
  const go = useNavigate()
  return (
    <Page title="From elsewhere" sub={s.beyond ? 'Other devices reach this Demido' : 'Only this computer reaches this Demido'} actions={<Button size="sm" onClick={() => showSettings(go, 'server')}>Settings</Button>}>
      {!s.beyond && (
        <>
          <Section title="Let other devices in">
            <div className="d-settings">
              <SettingRow icon={Network} full label="Run this in a terminal on this computer" desc="It asks which way suits you: your home network, your Tailscale network, a proxy here, or a domain of yours. It sets up the rest, and says what to do on the other device."><Command>demido server expose</Command></SettingRow>
            </div>
          </Section>
          <p className="sin-note">Tailscale Serve, or another proxy on this computer, may send other devices to Demido without its knowing. They sign in with what is set up here all the same.</p>
        </>
      )}
      {s.beyond && (
        <>
          <Section title="Where it is reached">
            <div className="d-settings">
              <SettingRow icon={Globe} full label="Address" desc="Open it on the other device."><Command>{s.beyond}</Command></SettingRow>
              <SettingRow icon={BadgeCheck} label="Certificate" desc={CERTIFICATE[s.tls]} details={s.certificate ? <><p>A device can compare its fingerprint before it trusts it:</p><p className="sin-print">{s.certificate}</p></> : undefined} />
            </div>
          </Section>
          {s.authority && (
            <Section title="Once on each device">
              <div className="d-settings">
                <SettingRow icon={FileKey} full label="Trust Demido’s own authority" desc="Download it on the device, install it there as a trusted authority (a CA certificate), and compare its fingerprint with this one first:">
                  <span className="sin-print">{s.authority}</span>
                  <a className="d-button d-button--sm" href="/authority.crt" download="demido-authority.crt"><Icon icon={Download} size="sm" />Download the authority</a>
                </SettingRow>
              </div>
            </Section>
          )}
          <Section title="Not any more">
            <div className="d-settings"><SettingRow icon={Unplug} full label="Keep Demido to this computer again" desc="Run this in a terminal on it. Other devices are cut off at once."><Command>demido server close</Command></SettingRow></div>
          </Section>
        </>
      )}
    </Page>
  )
}

/* ───────── passkeys ───────── */

function Passkeys({ s, act, read }: Of) {
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [taking, setTaking] = useState<Security['passkeys'][number] | null>(null)
  const possible = s.here.passkeys_possible && hasPasskeys()
  const add = async (e: FormEvent) => {
    e.preventDefault()
    setBusy(true)
    if (await act(() => makePasskey(name.trim()), 'The passkey is kept.', (why) => passkeyProblem(why, true))) setName('')
    setBusy(false)
  }
  return (
    <Page title="Passkeys" sub={s.passkeys.length ? plural(s.passkeys.length, 'passkey') : 'None yet'}>
      {possible && <NotFresh s={s} read={read} />}
      {s.passkeys.length === 0 && <Empty compact icon={KeyRound} title="No passkey yet" text="With one, your phone, your computer or a security key proves that it is you. Nothing to remember, and nothing that can be typed on a false page." />}
      {s.passkeys.length > 0 && (
        <div className="d-settings">
          {s.passkeys.map((p) => (
            <SettingRow key={p.id} icon={KeyRound} label={p.name} desc={<>For {p.rp_id} · {used('made', p.created_at, p.used_at)}</>}>
              <Button size="sm" variant="ghost" iconOnly disabled={!s.fresh} aria-label={`Remove ${p.name}…`} onClick={() => setTaking(p)}><Icon icon={Trash2} size="sm" /></Button>
            </SettingRow>
          ))}
        </div>
      )}
      <Section title="Add one">
        {possible ? (
          <form className="sin-add" onSubmit={(e) => void add(e)}>
            <div className="d-field">
              <label className="d-field__label" htmlFor="sin-name">What it is</label>
              <input id="sin-name" className="d-input" placeholder="My phone" maxLength={80} value={name} disabled={!s.fresh} onChange={(e) => setName(e.target.value)} />
              <span className="d-field__help">For {s.here.host.replace(/:\d+$/, '')}, the name you are at now.</span>
            </div>
            <Button type="submit" variant="primary" disabled={!s.fresh || busy}><Icon icon={Plus} size="sm" />{busy ? 'Waiting for your device…' : 'Add a passkey'}</Button>
          </form>
        ) : <p className="sin-note">{s.here.passkeys_possible ? 'This browser has no passkeys.' : coded(s.here.why_no_passkeys ?? '')} A passkey is made in a browser signed in at the name it is for.</p>}
      </Section>
      {taking && <Taking title={`Remove the passkey “${taking.name}”?`} text={`That device no longer signs in with it at ${taking.rp_id}.${lastWay(s, 'passkey') ? LAST_WAY : ''}`} verb="Remove" onClose={() => setTaking(null)} onYes={() => act(() => coreSend('DELETE', `/security/passkeys/${encodeURIComponent(taking.id)}`), `${taking.name} is removed.`)} />}
    </Page>
  )
}

/* ───────── the password and its code ───────── */

function PasswordAndCode({ s, act, read }: Of) {
  const [password, setPassword] = useState('')
  const [busy, setBusy] = useState(false)
  const [setUp, setSetUp] = useState<CodeSetUp | null>(null)
  const [taking, setTaking] = useState<'password' | 'code' | null>(null)
  const both = s.password && s.code
  const keep = async (e: FormEvent) => {
    e.preventDefault()
    setBusy(true)
    if (await act(() => coreSend('PUT', '/security/password', { password }), s.password ? 'The password is changed.' : 'The password is set.')) setPassword('')
    setBusy(false)
  }
  const start = async () => {
    try { setSetUp(await coreSend<CodeSetUp>('POST', '/security/code/start')) } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
  }
  const missing = [!s.password && 'a password', !s.code && 'a code'].filter(Boolean).join(' and ')
  return (
    <Page title="Password and code" sub={both ? 'Both are set up' : `Needs ${missing}`}>
      <NotFresh s={s} read={read} />
      <p className="sin-note">For where passkeys cannot work, such as an address by numbers at home. Both are asked together: the password, and a code from an authenticator app that works once.</p>
      <Section title="The password">
        <div className="d-settings">
          <SettingRow icon={RectangleEllipsis} label={s.password ? 'A password is set' : 'No password yet'}>
            {s.password && <Button size="sm" variant="ghost" disabled={!s.fresh} onClick={() => setTaking('password')}>Remove…</Button>}
          </SettingRow>
        </div>
        <form className="sin-add" onSubmit={(e) => void keep(e)}>
          <input type="text" name="username" autoComplete="username" value="Demido" readOnly hidden />
          <PasswordField label={s.password ? 'A new password' : 'Password'} kind="new-password" value={password} onChange={setPassword} disabled={!s.fresh}
            help={password && password.length < LEAST ? `${plural(LEAST - password.length, 'character')} more.` : `At least ${LEAST} characters. A few words in a row are easy to type and hard to guess.`} />
          <Button type="submit" variant={s.password ? undefined : 'primary'} disabled={!s.fresh || busy || password.length < LEAST}>{s.password ? 'Change it' : 'Set it'}</Button>
        </form>
      </Section>
      <Section title="The code">
        <div className="d-settings">
          <SettingRow icon={Smartphone} label={s.code ? 'An authenticator app is set up' : 'No authenticator app yet'} desc={s.code ? 'A new one takes the place of the one before.' : 'An app on your phone that shows a new code every 30 seconds: Aegis, Google Authenticator, 1Password and others.'}>
            {s.code && <Button size="sm" variant="ghost" disabled={!s.fresh} onClick={() => setTaking('code')}>Remove…</Button>}
            <Button size="sm" variant={s.code || !s.password ? undefined : 'primary'} disabled={!s.fresh} onClick={() => void start()}>{s.code ? 'Set up a new one…' : 'Set it up…'}</Button>
          </SettingRow>
        </div>
      </Section>
      {setUp && <SetUpCode setUp={setUp} act={act} onClose={() => setSetUp(null)} />}
      {taking && <Taking title={taking === 'password' ? 'Remove the password?' : 'Remove the authenticator app?'} text={`Signing in with the password and a code stops working.${both && lastWay(s, 'password') ? LAST_WAY : ''}`} verb="Remove" onClose={() => setTaking(null)}
        onYes={() => act(() => coreSend('DELETE', `/security/${taking}`), taking === 'password' ? 'The password is removed.' : 'The code is removed.')} />}
    </Page>
  )
}

/** The authenticator app is given its secret, and shows that it has it with a first code. */
function SetUpCode({ setUp, act, onClose }: { setUp: CodeSetUp; act: Act; onClose: () => void }) {
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState(false)
  const digits = code.replace(/\D/g, '')
  const keep = async (e: FormEvent) => {
    e.preventDefault()
    if (busy || digits.length < 6) return
    setBusy(true)
    if (await act(() => coreSend('POST', '/security/code/finish', { code: digits }), 'The code is set up.')) onClose()
    else setCode('')
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Set up the code"
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" type="submit" form="sin-first" disabled={busy || digits.length < 6}>Keep it</Button></>}>
      <form id="sin-first" className="sin-setup" onSubmit={(e) => void keep(e)}>
        <ol className="sin-steps">
          <li>Scan this with your authenticator app.
            <img className="sin-qr" src={`data:image/svg+xml;utf8,${encodeURIComponent(setUp.picture)}`} alt="QR code for the authenticator app" width={176} height={176} />
            Or type this secret into it: <Command name="the secret">{setUp.secret}</Command>
          </li>
          <li>
            <label htmlFor="sin-first-code">Type the code it shows.</label>
            <input id="sin-first-code" className="d-input sin-code" inputMode="numeric" autoComplete="one-time-code" placeholder="123 456" maxLength={12} spellCheck={false} value={code} onChange={(e) => setCode(e.target.value)} />
          </li>
        </ol>
      </form>
    </Dialog>
  )
}

/* ───────── paired computers ───────── */

function Computers({ s, act, read }: Of) {
  const [pairing, setPairing] = useState<{ code: string; until: number; had: number } | null>(null)
  const [taking, setTaking] = useState<Security['devices'][number] | null>(null)
  // On this computer the address is the one it has beyond it. A proxy or Tailscale Serve has one Demido does not know.
  const address = s.here.this_computer ? s.beyond : `${location.protocol}//${s.here.host}`
  const pair = async () => {
    try { setPairing({ code: (await coreSend<{ code: string }>('POST', '/security/pairing')).code, until: Date.now() + PAIRS_FOR_MS, had: s.devices.length }) } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
  }
  useEffect(() => {
    if (!pairing) return
    if (s.devices.length > pairing.had) { setPairing(null); return }
    const t = setTimeout(() => setPairing(null), Math.max(0, pairing.until - Date.now()))
    return () => clearTimeout(t)
  }, [pairing, s.devices.length])
  const button = <Button size="sm" variant={s.devices.length ? undefined : 'primary'} disabled={!s.fresh || Boolean(pairing)} onClick={() => void pair()}><Icon icon={Plus} size="sm" />Pair a computer</Button>
  return (
    <Page title="Paired computers" sub={s.devices.length ? plural(s.devices.length, 'computer') : 'None yet'} actions={s.devices.length ? button : undefined}>
      <NotFresh s={s} read={read} />
      {pairing && (
        <Section title="On the other computer">
          <div className="d-settings"><SettingRow icon={Laptop} full label="Run this in a terminal there" desc={`It works once, until ${clock(pairing.until)}.${address ? '' : ' In place of ADDRESS goes the one your proxy or Tailscale gives this Demido.'}`}><Command name="the command">{`demido remote add home ${address ?? 'ADDRESS'} ${pairing.code}`}</Command></SettingRow></div>
        </Section>
      )}
      {s.devices.length === 0 && !pairing && <Empty compact icon={Laptop} title="No computer is paired" text={`The demido command of another computer then works with this Demido, with a key of its own that you can take back.${address ? '' : ' This Demido has no address for other devices yet: that comes first, under From elsewhere, unless a proxy or Tailscale sends them to it.'}`} action={button} />}
      {s.devices.length > 0 && (
        <div className="d-settings">
          {s.devices.map((d) => (
            <SettingRow key={d.id} icon={Laptop} label={d.name} desc={used('paired', d.created_at, d.used_at)}>
              <Button size="sm" variant="ghost" onClick={() => setTaking(d)}>Take back…</Button>
            </SettingRow>
          ))}
        </div>
      )}
      {taking && <Taking title={`Take back the key of ${taking.name}?`} text="Its demido command no longer reaches this Demido. It can be paired again." verb="Take it back" onClose={() => setTaking(null)} onYes={() => act(() => coreSend('DELETE', `/security/devices/${encodeURIComponent(taking.id)}`), `${taking.name} no longer has a key.`)} />}
    </Page>
  )
}

/* ───────── browsers ───────── */

/** What it signed in with. */
const WITH: Record<Security['browsers'][number]['by'], string> = { unknown: '', link: 'with a link from the terminal', app: 'by itself', browser: 'with a link from another browser', passkey: 'with a passkey', password: 'with the password and a code' }
const nameOf = (b: Security['browsers'][number]) => (b.by === 'app' ? 'The Demido app' : b.name || 'A browser')

function Browsers({ s, act }: Of) {
  const [asking, setAsking] = useState(false)
  const [taking, setTaking] = useState<Security['browsers'][number] | null>(null)
  const others = s.browsers.filter((b) => !b.this).length
  return (
    <Page title="Browsers" sub={others > 0 ? `${s.browsers.length} signed in` : 'Only this one'}
      actions={others > 1 ? <Button size="sm" onClick={() => setAsking(true)}><Icon icon={LogOut} size="sm" />Sign the others out…</Button> : undefined}>
      <p className="sin-note">{others > 0 ? 'Not one you know, or a device you lost? Sign it out: what it shows is covered at once.' : 'A browser on another device is added here when it signs in.'}</p>
      <div className="d-settings">
        {s.browsers.map((b) => (
          <SettingRow key={b.id} icon={Globe} label={b.this ? `${nameOf(b)}, this one` : nameOf(b)}
            desc={<><span title={longTime(b.signed_in_at)}>Signed in {shortTime(b.signed_in_at)}{WITH[b.by] && ` ${WITH[b.by]}`}</span>{b.at && ` at ${b.at}`}{!b.this && <span title={longTime(b.used_at)}> · last used {shortTime(b.used_at)}</span>}</>}>
            {!b.this && <Button size="sm" variant="ghost" aria-label={`Sign out ${nameOf(b)}…`} onClick={() => setTaking(b)}>Sign out…</Button>}
          </SettingRow>
        ))}
      </div>
      {taking && <Taking title={`Sign out ${nameOf(taking)}?`} text="It has to sign in again. What is not sent there stays in that browser." verb="Sign it out" onClose={() => setTaking(null)} onYes={() => act(() => coreSend('DELETE', `/security/browsers/${encodeURIComponent(taking.id)}`), `${nameOf(taking)} is signed out.`)} />}
      {asking && <Taking title={`Sign out ${plural(others, 'other browser')}?`} text="Each has to sign in again. This one stays signed in." verb="Sign them out" onClose={() => setAsking(false)} onYes={() => act(() => coreSend<number>('POST', '/security/browsers/sign-out'), 'The other browsers are signed out.')} />}
    </Page>
  )
}
