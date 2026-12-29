/* How one gets into Demido, as the core has it: read once, and again whenever something of it changes. */
import { useCallback, useEffect, useState } from 'react'
import { coreGet, onCoreEvent, onMissed } from '@/data/core'

/** How a browser can sign in at the address it is at. */
export interface Here { host: string; this_computer: boolean; passkeys_possible: boolean; why_no_passkeys: string | null; passkey: boolean; password: boolean }
export interface PasskeyFacts { id: string; name: string; rp_id: string; created_at: number; used_at: number | null }
export interface Device { id: string; name: string; created_at: number; used_at: number | null }
/** A browser signed in. `by`: how. `at`: the address it signed in at, none on this computer. `this`: the one that asks. */
export interface SignedIn { id: string; name: string; by: 'unknown' | 'link' | 'app' | 'browser' | 'passkey' | 'password'; at: string; signed_in_at: number; used_at: number; this: boolean }
export interface Security {
  here: Here
  passkeys: PasskeyFacts[]
  password: boolean
  code: boolean
  devices: Device[]
  /** The browsers signed in, this one first. */
  browsers: SignedIn[]
  /** Whether this browser signed in lately enough to change how one signs in. */
  fresh: boolean
  certificate: string | null
  authority: string | null
  /** The address it is reached at beyond this computer, if it is. */
  beyond: string | null
  tls: 'files' | 'lan' | 'acme'
}
/** What an authenticator app needs: `picture` is a QR code, as SVG. */
export interface CodeSetUp { address: string; secret: string; picture: string }

const CHANGES = ['passkey', 'passkey_added', 'passkey_removed', 'password', 'password_set', 'password_removed', 'code_set', 'code_removed', 'device_paired', 'device_removed', 'browser_signed_out', 'browsers_signed_out']

export function useSecurity(): { now: Security | null; problem: string | null; read: () => Promise<void> } {
  const [now, setNow] = useState<Security | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const read = useCallback(() => coreGet<Security>('/security').then((s) => { setNow(s); setProblem(null) }, (e: Error) => setProblem(e.message)), [])
  useEffect(() => {
    void read()
    const stops = [...CHANGES.map((what) => onCoreEvent(`signin.${what}`, () => void read())), onMissed(() => void read())]
    // Signed in again in a terminal or another tab: what may be changed is another then.
    const back = () => void read()
    window.addEventListener('focus', back)
    return () => { stops.forEach((stop) => stop()); window.removeEventListener('focus', back) }
  }, [read])
  return { now, problem, read }
}
