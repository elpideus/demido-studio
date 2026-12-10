/* Signing in from elsewhere (DECISIONS F24 to F27).
   On this computer a browser gets in with `demido open`. From elsewhere: a passkey, where Demido is reached by a name
   over HTTPS; the password with a code from an authenticator app, where it is reached by numbers; and paired devices,
   for the command line of another computer. This screen sets them up and takes them back; `SignInBox` is what a
   browser that is not signed in sees. */
import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { Download, KeyRound, Laptop, LogOut, Plus, ShieldCheck, Trash2 } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { coreGet, coreSend } from '@/data/core'
import { toast } from '@/data/store'
import { Button, Facts, Icon, Page, Section, Signal } from '@/ui'

interface Here { host: string; this_computer: boolean; passkeys_possible: boolean; why_no_passkeys: string | null; passkey: boolean; password: boolean }
interface PasskeyFacts { id: string; name: string; rp_id: string; created_at: number; used_at: number | null }
interface Device { id: string; name: string; created_at: number; used_at: number | null }
interface Security { here: Here; passkeys: PasskeyFacts[]; password: boolean; code: boolean; devices: Device[]; browsers: number; fresh: boolean; certificate: string | null; authority: string | null; beyond: string | null; tls: 'files' | 'lan' | 'acme' }
interface CodeSetUp { address: string; secret: string; picture: string }

const WHEN = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

// ── WebAuthn's JSON, both ways: the browser's own where it has it (parse…FromJSON, toJSON), by hand where not. ──
const fromB64 = (s: string) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/').padEnd(Math.ceil(s.length / 4) * 4, '=')), (c) => c.charCodeAt(0)).buffer
const toB64 = (b: ArrayBuffer | null) => (b ? btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '') : null)
type Json = Record<string, unknown>
function creationOptions(o: Json): PublicKeyCredentialCreationOptions {
  const pk = PublicKeyCredential as unknown as { parseCreationOptionsFromJSON?: (o: Json) => PublicKeyCredentialCreationOptions }
  if (pk.parseCreationOptionsFromJSON) return pk.parseCreationOptionsFromJSON(o)
  const user = o.user as Json
  return { ...(o as object), challenge: fromB64(o.challenge as string), user: { ...user, id: fromB64(user.id as string) }, excludeCredentials: ((o.excludeCredentials as Json[]) ?? []).map((c) => ({ ...c, id: fromB64(c.id as string) })) } as unknown as PublicKeyCredentialCreationOptions
}
function requestOptions(o: Json): PublicKeyCredentialRequestOptions {
  const pk = PublicKeyCredential as unknown as { parseRequestOptionsFromJSON?: (o: Json) => PublicKeyCredentialRequestOptions }
  if (pk.parseRequestOptionsFromJSON) return pk.parseRequestOptionsFromJSON(o)
  return { ...(o as object), challenge: fromB64(o.challenge as string), allowCredentials: ((o.allowCredentials as Json[]) ?? []).map((c) => ({ ...c, id: fromB64(c.id as string) })) } as unknown as PublicKeyCredentialRequestOptions
}
function asJson(c: PublicKeyCredential): Json {
  const own = (c as unknown as { toJSON?: () => Json }).toJSON
  if (own) return own.call(c)
  const r = c.response as AuthenticatorAttestationResponse & AuthenticatorAssertionResponse
  const response: Json = { clientDataJSON: toB64(r.clientDataJSON) }
  if ('attestationObject' in r) response.attestationObject = toB64(r.attestationObject)
  if ('authenticatorData' in r) { response.authenticatorData = toB64(r.authenticatorData); response.signature = toB64(r.signature); response.userHandle = toB64(r.userHandle) }
  return { id: c.id, rawId: toB64(c.rawId), type: c.type, response, clientExtensionResults: c.getClientExtensionResults() }
}

/** Signs this browser in with a passkey made for the name it is at. */
async function passkeyIn() {
  const s = await coreSend<{ id: string; asked: { publicKey: Json } }>('POST', '/sign-in/passkey/start')
  const c = (await navigator.credentials.get({ publicKey: requestOptions(s.asked.publicKey) })) as PublicKeyCredential | null
  if (!c) throw new Error('No passkey was given.')
  await coreSend('POST', '/sign-in/passkey/finish', { id: s.id, signed: asJson(c) })
}

/** What a browser that is not signed in sees: how it can sign in at the address it is at. */
export function SignInBox({ version }: { version: string }) {
  const [here, setHere] = useState<Here | null>(null)
  const [password, setPassword] = useState('')
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  useEffect(() => { coreGet<Here>('/sign-in').then(setHere, () => setHere(null)) }, [])
  const done = () => window.location.reload()
  const tried = async (f: () => Promise<unknown>) => {
    setBusy(true); setProblem(null)
    try { await f(); done() } catch (e) { setProblem((e as Error).message) }
    setBusy(false)
  }
  if (!here || here.this_computer) {
    return (
      <Signal level="caution" actions={<Button size="sm" onClick={done}>Look again</Button>}>
        Demido {version} is running on this computer, but this browser is not signed in to it, so what you see is the scripted preview. Run <code>demido open</code> in a terminal to sign this browser in.
      </Signal>
    )
  }
  return (
    <div className="d-card signin-box"><div className="d-card__body app-stack">
      <span className="d-type-title-3">Sign in to Demido at {here.host}</span>
      {here.passkey && <Button variant="primary" disabled={busy} onClick={() => void tried(passkeyIn)}><Icon icon={KeyRound} />Sign in with a passkey</Button>}
      {here.password && (
        <form className="app-stack" onSubmit={(e) => { e.preventDefault(); void tried(() => coreSend('POST', '/sign-in/password', { password, code })) }}>
          <input className="d-input" type="password" autoComplete="current-password" placeholder="Password" aria-label="Password" value={password} onChange={(e) => setPassword(e.target.value)} />
          <input className="d-input" inputMode="numeric" autoComplete="one-time-code" placeholder="The code your authenticator app shows" aria-label="Code" value={code} onChange={(e) => setCode(e.target.value)} />
          <Button type="submit" variant={here.passkey ? undefined : 'primary'} disabled={busy || !password || code.trim().length < 6}>Sign in</Button>
        </form>
      )}
      {!here.passkey && !here.password && (
        <p className="d-text-secondary" style={{ margin: 0 }}>
          No way in is set up for this address yet. On the computer Demido runs on, run <code>demido open --remote</code> and open the link it prints here, within a minute. Then, in Settings, under Signing in, add {here.passkeys_possible ? 'a passkey' : 'a password and a code'} for next time.
        </p>
      )}
      {!here.passkeys_possible && here.why_no_passkeys && here.passkey === false && <p className="d-type-caption d-text-tertiary" style={{ margin: 0 }}>{here.why_no_passkeys}</p>}
      {problem && <Signal level="caution">{problem}</Signal>}
    </div></div>
  )
}

/** Signing in from elsewhere, set up and taken back. */
function SignInPage() {
  const [s, setS] = useState<Security | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [name, setName] = useState('')
  const [password, setPassword] = useState('')
  const [setUp, setSetUp] = useState<CodeSetUp | null>(null)
  const [first, setFirst] = useState('')
  const [pairing, setPairing] = useState<string | null>(null)
  const read = () => coreGet<Security>('/security').then((got) => { setS(got); setError(null) }, (e: Error) => setError(e.message))
  useEffect(() => { void read() }, [])
  const act = async (f: () => Promise<unknown>, said?: string) => {
    try { await f(); if (said) toast(said, undefined, 'task-done') } catch (e) { toast((e as Error).message, undefined, 'task-failed') }
    void read()
  }
  if (!s) return <Page narrow title="Signing in" lead="How you get into Demido from elsewhere.">{error && <Signal level="caution">{error}</Signal>}</Page>
  const here = s.here
  const addPasskey = () => act(async () => {
    const started = await coreSend<{ id: string; asked: { publicKey: Json } }>('POST', '/security/passkeys/start', { name })
    const c = (await navigator.credentials.create({ publicKey: creationOptions(started.asked.publicKey) })) as PublicKeyCredential | null
    if (!c) throw new Error('No passkey was made.')
    await coreSend('POST', '/security/passkeys/finish', { id: started.id, made: asJson(c) })
    setName('')
  }, 'The passkey is kept.')
  const address = here.this_computer ? (s.beyond ?? 'https://<this Demido’s name>:<port>') : `${location.protocol === 'https:' ? 'https' : 'http'}://${here.host}`
  return (
    <Page narrow title="Signing in" lead={<>How you get into Demido from elsewhere. On this computer, <code>demido open</code> signs a browser in.</>}>
      {!s.fresh && <Signal level="note">To change how you sign in, sign in again first ({here.this_computer ? <>run <code>demido open</code></> : 'with a passkey, or the password and a code'}), then change it within fifteen minutes. Taking a device back needs no new sign-in.</Signal>}

      <Section title="Reached from elsewhere" about={<>Set up from a terminal with <code>demido server expose</code>: the same network, your tailnet, a proxy on this computer, or a domain of yours. <code>demido server close</code> keeps Demido to this computer again.</>}>
        <div className="d-card"><div className="d-card__body app-stack">
          <Facts rows={[
            ['Address', s.beyond ? <code className="d-mono">{s.beyond}</code> : 'None of its own: only this computer, or what Tailscale Serve or a proxy here sends to it'],
            ...(s.beyond ? [['Certificate', s.tls === 'lan' ? 'Demido’s own, for this network' : s.tls === 'acme' ? 'From Let’s Encrypt, renewed by Demido' : 'Your own files'] as [string, string]] : []),
          ]} />
          {s.beyond && s.authority && (
            <div className="app-stack">
              <p style={{ margin: 0 }}>Each device trusts Demido’s own authority once. Download it on the device and install it as a trusted authority (a CA certificate); first compare its fingerprint with this one:</p>
              <code className="d-mono" style={{ overflowWrap: 'anywhere' }}>{s.authority}</code>
              <div><a className="d-button d-button--sm" href="/authority.crt" download="demido-authority.crt"><Icon icon={Download} size="sm" />Download the authority</a></div>
            </div>
          )}
          {s.certificate && <p className="d-type-caption d-text-secondary" style={{ margin: 0, overflowWrap: 'anywhere' }}>This server’s certificate, for a device to compare before it trusts it: <code className="d-mono">{s.certificate}</code></p>}
        </div></div>
      </Section>

      <Section title="Passkeys" hint="For Demido reached by a name over HTTPS: your phone, your computer or a security key proves it is you.">
        <div className="d-card"><div className="d-card__body app-stack">
          {s.passkeys.length === 0 && <p className="d-text-secondary" style={{ margin: 0 }}>No passkey yet.</p>}
          {s.passkeys.map((p) => (
            <div key={p.id} className="app-row">
              <Icon icon={KeyRound} />
              <div className="app-stack" style={{ gap: 0, flex: 1 }}><span>{p.name}</span><span className="d-type-caption d-text-secondary">For {p.rp_id} · made {WHEN.format(p.created_at)}{p.used_at ? ` · last used ${WHEN.format(p.used_at)}` : ''}</span></div>
              <Button size="sm" variant="ghost" disabled={!s.fresh} onClick={() => void act(() => coreSend('DELETE', `/security/passkeys/${encodeURIComponent(p.id)}`), `${p.name} is removed.`)}><Icon icon={Trash2} size="sm" />Remove</Button>
            </div>
          ))}
          {here.passkeys_possible ? (
            <form className="app-row" onSubmit={(e) => { e.preventDefault(); void addPasskey() }}>
              <input className="d-input" style={{ flex: 1 }} placeholder="Its name: “My phone”" aria-label="The passkey's name" value={name} onChange={(e) => setName(e.target.value)} />
              <Button type="submit" disabled={!s.fresh}><Icon icon={Plus} size="sm" />Add a passkey for {here.host.split(':')[0]}</Button>
            </form>
          ) : <p className="d-type-caption d-text-secondary" style={{ margin: 0 }}>{here.why_no_passkeys} A passkey is made from a browser signed in at the name it is for.</p>}
        </div></div>
      </Section>

      <Section title="A password and a code" hint="For Demido reached by numbers (a LAN address), where passkeys cannot work: both together, the code from an authenticator app.">
        <div className="d-card"><div className="d-card__body app-stack">
          <Facts rows={[['Password', s.password ? 'Set' : 'Not set'], ['Code', s.code ? 'Set up' : 'Not set up'], ['Signing in with them', s.password && s.code ? 'Works' : 'Needs both']]} />
          <form className="app-row" onSubmit={(e) => { e.preventDefault(); void act(() => coreSend('PUT', '/security/password', { password }), 'The password is set.').then(() => setPassword('')) }}>
            <input className="d-input" style={{ flex: 1 }} type="password" autoComplete="new-password" placeholder="A password of at least 12 characters" aria-label="New password" value={password} onChange={(e) => setPassword(e.target.value)} />
            <Button type="submit" disabled={!s.fresh || password.length < 12}>{s.password ? 'Change it' : 'Set it'}</Button>
            {s.password && <Button variant="ghost" disabled={!s.fresh} onClick={() => void act(() => coreSend('DELETE', '/security/password'), 'The password is removed.')}>Remove</Button>}
          </form>
          {setUp ? (
            <div className="app-stack">
              <p style={{ margin: 0 }}>Scan this with your authenticator app, or type the secret into it; then type the code it shows.</p>
              <img src={`data:image/svg+xml;utf8,${encodeURIComponent(setUp.picture)}`} alt="The code's set-up, as a QR code" width={200} height={200} style={{ background: '#fff', borderRadius: 'var(--d-radius-md)' }} />
              <code className="d-mono">{setUp.secret}</code>
              <form className="app-row" onSubmit={(e) => { e.preventDefault(); void act(async () => { await coreSend('POST', '/security/code/finish', { code: first }); setSetUp(null); setFirst('') }, 'The code is set up.') }}>
                <input className="d-input" inputMode="numeric" placeholder="The code it shows" aria-label="The first code" value={first} onChange={(e) => setFirst(e.target.value)} />
                <Button type="submit" variant="primary" disabled={first.trim().length < 6}>Keep it</Button>
                <Button variant="ghost" onClick={() => setSetUp(null)}>Cancel</Button>
              </form>
            </div>
          ) : (
            <div className="app-row">
              <Button disabled={!s.fresh} onClick={() => void act(async () => setSetUp(await coreSend<CodeSetUp>('POST', '/security/code/start')))}>{s.code ? 'Set up a new code' : 'Set up the code'}</Button>
              {s.code && <Button variant="ghost" disabled={!s.fresh} onClick={() => void act(() => coreSend('DELETE', '/security/code'), 'The code is removed.')}>Remove</Button>}
            </div>
          )}
        </div></div>
      </Section>

      <Section title="Paired devices" hint="The command line of another computer, with a token of its own that you can take back.">
        <div className="d-card"><div className="d-card__body app-stack">
          {s.devices.length === 0 && <p className="d-text-secondary" style={{ margin: 0 }}>No device is paired.</p>}
          {s.devices.map((d) => (
            <div key={d.id} className="app-row">
              <Icon icon={Laptop} />
              <div className="app-stack" style={{ gap: 0, flex: 1 }}><span>{d.name}</span><span className="d-type-caption d-text-secondary">Paired {WHEN.format(d.created_at)}{d.used_at ? ` · last used ${WHEN.format(d.used_at)}` : ''}</span></div>
              <Button size="sm" variant="ghost" onClick={() => void act(() => coreSend('DELETE', `/security/devices/${encodeURIComponent(d.id)}`), `${d.name} is taken back.`)}><Icon icon={Trash2} size="sm" />Take back</Button>
            </div>
          ))}
          {pairing ? (
            <Signal level="note">On the other computer, within ten minutes: <code>demido remote add home {address} {pairing}</code></Signal>
          ) : <div><Button disabled={!s.fresh} onClick={() => void act(async () => setPairing((await coreSend<{ code: string }>('POST', '/security/pairing')).code))}><Icon icon={Plus} size="sm" />Pair a device</Button></div>}
        </div></div>
      </Section>

      <Section title="Browsers">
        <div className="d-card"><div className="d-card__body app-row">
          <span style={{ flex: 1 }}>{s.browsers === 1 ? 'One browser is signed in: this one.' : `${s.browsers} browsers are signed in.`}</span>
          <Button size="sm" disabled={s.browsers < 2} onClick={() => void act(async () => { const n = await coreSend<number>('POST', '/security/browsers/sign-out'); toast(n === 1 ? 'One other browser is signed out.' : `${n} other browsers are signed out.`, undefined, 'task-done') })}><Icon icon={LogOut} size="sm" />Sign out every other browser</Button>
        </div></div>
      </Section>
    </Page>
  )
}

function OpenSignIn() {
  const navigate = useNavigate()
  return <Button onClick={() => navigate('/signing-in')}>Open Signing in</Button>
}

export const feature: Feature = {
  id: 'signin', title: 'Signing in', icon: ShieldCheck, group: 'system', order: 7, path: 'signing-in', Page: SignInPage,
  // Reached from Settings.
  nav: [],
  settings: [
    {
      id: 'signin', title: 'Signing in', order: 8,
      settings: [
        { id: 'signin.open', type: 'custom', label: 'Signing in from elsewhere', desc: 'Passkeys, a password with a code, paired devices, and the browsers signed in.', default: null, Control: OpenSignIn, action: true },
      ],
    },
  ],
}
