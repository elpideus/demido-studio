/* Passkeys, between the browser and the core: WebAuthn's JSON both ways, the browser's own where it has it
   (parse…FromJSON, toJSON), by hand where not; and what a browser says when it goes wrong, in plain words. */
import { coreSend } from '@/data/core'

type Json = Record<string, unknown>
const fromB64 = (s: string) => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/').padEnd(Math.ceil(s.length / 4) * 4, '=')), (c) => c.charCodeAt(0)).buffer
const toB64 = (b: ArrayBuffer | null) => (b ? btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '') : null)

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

/** Whether this browser knows passkeys at all. */
export const hasPasskeys = () => typeof PublicKeyCredential !== 'undefined' && Boolean(navigator.credentials)

/** A browser's own words for these are written for programmers, with a link to the standard. */
export function passkeyProblem(e: unknown, making = false): string {
  switch ((e as Error).name) {
    case 'NotAllowedError': return `No passkey was ${making ? 'made' : 'used'}: the question was closed, or it took too long.`
    case 'InvalidStateError': return making ? 'This device has a passkey for this Demido already.' : 'This device has no passkey for this Demido.'
    case 'SecurityError': return 'This browser allows no passkeys at this address.'
    case 'NotSupportedError': return 'This device cannot make the kind of passkey Demido needs.'
    // The core gives the reason of the check in brackets: it says nothing to a person.
    default: return (e as Error).message.replace(/^(The passkey was not accepted) \(.*\)\.$/s, '$1. It may be one that was removed in Demido.')
  }
}

/** Signs this browser in with a passkey made for the name it is at. */
export async function passkeyIn() {
  const s = await coreSend<{ id: string; asked: { publicKey: Json } }>('POST', '/sign-in/passkey/start')
  const c = (await navigator.credentials.get({ publicKey: requestOptions(s.asked.publicKey) })) as PublicKeyCredential | null
  if (!c) throw new Error('No passkey was used.')
  await coreSend('POST', '/sign-in/passkey/finish', { id: s.id, signed: asJson(c) })
}

/** Makes a passkey for the name this browser is at, and keeps it under a name of the person's. */
export async function makePasskey(name: string) {
  const s = await coreSend<{ id: string; asked: { publicKey: Json } }>('POST', '/security/passkeys/start', { name })
  const c = (await navigator.credentials.create({ publicKey: creationOptions(s.asked.publicKey) })) as PublicKeyCredential | null
  if (!c) throw new Error('No passkey was made.')
  await coreSend('POST', '/security/passkeys/finish', { id: s.id, made: asJson(c) })
}
