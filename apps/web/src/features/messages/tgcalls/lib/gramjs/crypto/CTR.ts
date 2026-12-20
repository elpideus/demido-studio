/* Demido: AES-256-CTR with the browser's WebCrypto in place of Telegram Web A's gramjs CTR (DECISIONS G49). The
   counter is the whole 16-byte block, big-endian, as gramjs's (Node's "aes-256-ctr"). WebCrypto answers later,
   so `encrypt` and `decrypt` are awaited where Telegram Web A calls them at once (lib/calls/signaling/packetCipher). */
export class CTR {
  constructor(private key: Uint8Array, private iv: Uint8Array) {
    if (!(key instanceof Uint8Array) || !(iv instanceof Uint8Array) || iv.length !== 16) {
      throw new Error('Key and iv need to be a buffer')
    }
  }

  private async run(data: Uint8Array) {
    const key = await crypto.subtle.importKey('raw', new Uint8Array(this.key), 'AES-CTR', false, ['encrypt'])
    return new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-CTR', counter: new Uint8Array(this.iv), length: 128 }, key, new Uint8Array(data)))
  }

  encrypt(data: Uint8Array) {
    return this.run(data)
  }

  decrypt(data: Uint8Array) {
    return this.run(data)
  }
}
