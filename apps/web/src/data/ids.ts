/** An id nobody else has. `crypto.randomUUID` is only there on a page the browser trusts (https, or this computer): a
    Demido opened over plain http from another one has the numbers it is made of, and not the function. */
export function freshId(): string {
  if (typeof crypto.randomUUID === 'function') return crypto.randomUUID()
  return [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, '0')).join('')
}
