/* minisign's keys and signatures (https://jedisct1.github.io/minisign/), as far as the release needs them: checking what
   Tauri's signer wrote, as the updaters check it, and making a key of a moment's own for a trial. Node has the two
   algorithms, Ed25519 and BLAKE2b, itself. The project's own signatures are made by Tauri's signer, never here. */
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, randomBytes, sign, verify } from 'node:crypto'

const digest = (bytes) => createHash('blake2b512').update(bytes).digest()

/** A public half: the line `RW…`, base64 of "Ed", the key's number and the key. Null when it is none. */
export function publicKey(line) {
  const bytes = Buffer.from(line ?? '', 'base64')
  if (bytes.length !== 42 || bytes.subarray(0, 2).toString() !== 'Ed') return null
  return { number: bytes.subarray(2, 10), key: createPublicKey({ key: { kty: 'OKP', crv: 'Ed25519', x: bytes.subarray(10).toString('base64url') }, format: 'jwk' }) }
}

/** Checks a file against the text of its signature: whose key, the file, and the comment that is signed too, which it gives
    back. Throws with the reason when one does not hold. */
export function check(bytes, text, half) {
  const lines = text.split('\n')
  const signed = Buffer.from(lines[1] ?? '', 'base64')
  const comment = /^trusted comment: (.*)$/.exec(lines[2] ?? '')?.[1]
  const whole = Buffer.from(lines[3] ?? '', 'base64')
  // "ED": the signature is of the file's digest. minisign's old way ("Ed", of the file itself) is written by nothing here.
  if (signed.length !== 74 || signed.subarray(0, 2).toString() !== 'ED' || comment === undefined || whole.length !== 64) throw new Error('it is not a signature as Tauri writes one')
  if (!signed.subarray(2, 10).equals(half.number)) throw new Error('it was made with another key')
  if (!verify(null, digest(bytes), half.key, signed.subarray(10))) throw new Error('it is not the signature of this file')
  if (!verify(null, Buffer.concat([signed.subarray(10), Buffer.from(comment)]), half.key, whole)) throw new Error('its comment was changed after signing')
  return comment
}

/** A key for a trial: its public half (`RW…`), how it signs, and `kept`, from which it is had again. */
export function newKey(kept) {
  const privateKey = kept ? createPrivateKey({ key: kept.jwk, format: 'jwk' }) : generateKeyPairSync('ed25519').privateKey
  const open = createPublicKey(privateKey)
  const number = kept ? Buffer.from(kept.number, 'hex') : randomBytes(8)
  return {
    kept: { jwk: privateKey.export({ format: 'jwk' }), number: number.toString('hex') },
    public: Buffer.concat([Buffer.from('Ed'), number, Buffer.from(open.export({ format: 'jwk' }).x, 'base64url')]).toString('base64'),
    sign(bytes, comment) {
      const signature = sign(null, digest(bytes), privateKey)
      const whole = sign(null, Buffer.concat([signature, Buffer.from(comment)]), privateKey)
      return `untrusted comment: signature\n${Buffer.concat([Buffer.from('ED'), number, signature]).toString('base64')}\ntrusted comment: ${comment}\n${whole.toString('base64')}\n`
    },
  }
}
