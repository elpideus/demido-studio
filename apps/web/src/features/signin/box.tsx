/* Signing in (DECISIONS F24, F25): what a browser that is not let in sees, over the whole window. At a name over HTTPS a
   passkey comes first; the password goes with the code of an authenticator app, and is never told apart from it when one
   of them is wrong. On the computer Demido runs on, `demido open` lets a browser in; the desktop app lets itself in when
   it starts. */
import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react'
import { KeyRound } from 'lucide-react'
import { Command } from '@/app/command'
import { Gate } from '@/app/gate'
import { reloadWindow } from '@/app/reload'
import { coreGet, coreSend, CoreProblem } from '@/data/core'
import { inTheDesktopApp } from '@/data/schedules'
import { Button, cx, Icon, Signal, Skeleton } from '@/ui'
import { clock } from '@/ui/format'
import { PasswordField } from './password'
import type { Here } from './security'
import { hasPasskeys, passkeyIn, passkeyProblem } from './webauthn'
import './signin.css'

/** Until when the core takes no more tries from here, where it says so. */
export const heldUntil = (e: unknown, now = Date.now()): number | null => (e instanceof CoreProblem && e.retryAfterS ? now + e.retryAfterS * 1000 : null)

export function SignInBox({ version }: { version: string }) {
  const [here, setHere] = useState<Here | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const look = useCallback(() => coreGet<Here>('/sign-in').then((h) => { setHere(h); setProblem(null) }, (e: Error) => setProblem(e.message)), [])
  useEffect(() => { void look() }, [look])
  // Let in meanwhile, in another tab of this browser: this one goes on.
  const letIn = useCallback(() => coreGet('/settings/server.address').then(() => reloadWindow(), () => false), [])
  useEffect(() => {
    const again = () => { if (!document.hidden) void letIn() }
    window.addEventListener('focus', again)
    document.addEventListener('visibilitychange', again)
    return () => { window.removeEventListener('focus', again); document.removeEventListener('visibilitychange', again) }
  }, [letIn])
  if (!here) {
    return (
      <Gate title="Sign in to Demido">
        {problem ? <><Signal level="caution">{problem}</Signal><Button size="lg" className="gate__wide" onClick={() => void look()}>Try again</Button></> : <Skeleton rows={2} />}
      </Gate>
    )
  }
  if (here.this_computer) return <OnThisComputer version={version} letIn={letIn} />
  return (
    <Gate title="Sign in to Demido" sub={here.host}>
      {here.passkey || here.password ? <Ways here={here} onIn={reloadWindow} /> : <NoWay here={here} />}
    </Gate>
  )
}

function OnThisComputer({ version, letIn }: { version: string; letIn: () => Promise<boolean> }) {
  const [not, setNot] = useState(false)
  const app = inTheDesktopApp()
  return (
    <Gate title={app ? 'This window is not signed in' : 'Open Demido in this browser'} sub={`Demido ${version} runs on this computer`}>
      {app
        ? <p className="gate__text">Close the app from its icon in the system's tray, and open it again: it signs itself in. Closing this window alone is not enough.</p>
        : <>
            <p className="gate__text">This browser is not signed in to it yet. Run this in a terminal, and Demido opens here:</p>
            <Command>demido open</Command>
          </>}
      <p className="gate__text" role="status">{not ? 'Not signed in yet.' : ''}</p>
      <Button size="lg" className="gate__wide" data-first="" onClick={() => { setNot(false); void letIn().then((ok) => setNot(!ok)) }}>Look again</Button>
    </Gate>
  )
}

/** Nothing is set up for this address: how the first way in is made. */
function NoWay({ here }: { here: Here }) {
  return (
    <>
      <p className="gate__text">No way to sign in is set up for this address yet. To let this browser in once:</p>
      <ol className="sin-steps">
        <li>On the computer Demido runs on, run <Command>demido open --remote</Command></li>
        <li>Open the link it prints in this browser, within a minute.</li>
        <li>For next time, add {here.passkeys_possible ? 'a passkey' : 'a password and a code'} in Settings, under Signing in.</li>
      </ol>
      {here.why_no_passkeys && <p className="gate__sub">{here.why_no_passkeys}</p>}
    </>
  )
}

/** The ways in that are set up here. `onIn`: goes on once let in; `false` when Demido did not answer then. */
export function Ways({ here, onIn }: { here: Here; onIn: () => Promise<boolean> }) {
  const byPasskey = here.passkey && hasPasskeys()
  const [password, setPassword] = useState('')
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState<'passkey' | 'password' | null>(null)
  const [problem, setProblem] = useState<{ of: 'passkey' | 'password'; text: string } | null>(null)
  const [held, setHeld] = useState<number | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const codeBox = useRef<HTMLInputElement>(null)
  useEffect(() => { box.current?.querySelector<HTMLElement>('[data-first]')?.focus() }, [])
  useEffect(() => {
    if (held === null) return
    const t = setTimeout(() => { setHeld(null); setProblem(null) }, Math.max(0, held - Date.now()))
    return () => clearTimeout(t)
  }, [held])

  const attempt = async (how: 'passkey' | 'password', go: () => Promise<unknown>) => {
    setBusy(how); setProblem(null)
    try {
      await go()
      // Let in: this page stays as it is until the new one is there.
      if (await onIn()) return
      setProblem({ of: how, text: 'You are signed in, but Demido is not answering now. Load this page again in a moment.' })
    } catch (e) {
      const until = heldUntil(e)
      setHeld(until)
      // Of a wait of minutes, when it is over; of one of seconds, the core's own words.
      setProblem({ of: how, text: until && until - Date.now() >= 60_000 ? `Too many wrong tries from here. You can try again at ${clock(until)}.` : until || how === 'password' ? (e as Error).message : passkeyProblem(e) })
      // A code works once: the next try needs the next one.
      if (how === 'password') { setCode(''); codeBox.current?.focus() }
    }
    setBusy(null)
  }
  const wrong = problem?.of === 'password' && held === null ? 'sin-problem' : undefined
  const digits = code.replace(/\D/g, '')
  const send = (e: FormEvent) => { e.preventDefault(); if (!busy && !held && password && digits.length >= 6) void attempt('password', () => coreSend('POST', '/sign-in/password', { password, code: digits })) }
  return (
    <div ref={box} className="sin-ways">
      {byPasskey && <Button variant="primary" size="lg" className="gate__wide" data-first="" disabled={Boolean(busy)} onClick={() => void attempt('passkey', passkeyIn)}><Icon icon={KeyRound} />{busy === 'passkey' ? 'Waiting for your passkey…' : 'Sign in with a passkey'}</Button>}
      {here.passkey && !byPasskey && <p className="gate__text">This browser has no passkeys. {here.password ? 'Use the password and a code.' : 'Open this address in another browser.'}</p>}
      {byPasskey && here.password && <p className="sin-or"><span>or</span></p>}
      {here.password && (
        <form className="sin-form" onSubmit={send}>
          {/* A password manager keeps a password beside a name. Demido has one person, so the name is its own. */}
          <input type="text" name="username" autoComplete="username" value="Demido" readOnly hidden />
          <PasswordField label="Password" kind="current-password" large value={password} onChange={setPassword} first={!byPasskey} wrong={wrong} sending={busy === 'password'} />
          <div className="d-field">
            <label className="d-field__label" htmlFor="sin-code">Code</label>
            <input ref={codeBox} id="sin-code" className="d-input d-input--lg sin-code" name="code" inputMode="numeric" autoComplete="one-time-code" placeholder="123 456" maxLength={12} spellCheck={false}
              value={code} onChange={(e) => setCode(e.target.value)} aria-invalid={wrong ? true : undefined} aria-describedby={cx('sin-code-help', wrong)} />
            <span id="sin-code-help" className="d-field__help">From your authenticator app. It changes every 30 seconds.</span>
          </div>
          <Button type="submit" size="lg" className="gate__wide" variant={byPasskey ? undefined : 'primary'} disabled={Boolean(busy) || held !== null || !password || digits.length < 6}>{busy === 'password' ? 'Signing in…' : 'Sign in'}</Button>
        </form>
      )}
      {problem && <div id="sin-problem" role="alert"><Signal level="caution">{problem.text}</Signal></div>}
      {!here.passkeys_possible && here.why_no_passkeys && <p className="gate__sub">{here.why_no_passkeys}</p>}
    </div>
  )
}
