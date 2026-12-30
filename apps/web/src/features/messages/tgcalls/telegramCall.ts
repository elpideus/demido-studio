/* A Telegram call, run by this window as Telegram Web A runs one (DECISIONS G49): its steps follow Telegram Web A's
   src/global/actions/apiUpdaters/calls.async.ts, src/api/gramjs/methods/phoneCallState.ts and
   src/util/phoneCallEngine.ts (GPL-3.0-or-later), with Demido's core carrying what goes to and from Telegram.

   The caller's window makes its half of the key and gives Telegram only its hash; the answer's window gives its
   half; the caller, once it has that, gives its own and the key's fingerprint; both then hold one key, shown as
   four emojis the two people can compare. The key never leaves this window. The signaling (WebRTC's offers,
   answers and candidates) goes encrypted with it, over the core's WebSocket and Telegram; the call itself is WebRTC,
   through Telegram's TURN servers, or straight between the two when Telegram allows it. */
import { coreGet, coreSend } from '@/data/core'
import { dismissToast, toast } from '@/data/toasts'
import { throughSpeaker } from '@/data/voice'
import type { P2pMessage } from './lib/calls/p2p/messages'
import { P2pCall, type P2pCallState, type P2pCallStreams } from './lib/calls/p2p/p2pCall'
import { CallKeyExchange } from './lib/calls/signaling/callKeyExchange'
import { SignalingChannel } from './lib/calls/signaling/signalingChannel'
import { EMOJI_DATA, EMOJI_OFFSETS } from './util/phoneCallEmojiConstants'

/** What Telegram says of a call, as the core keeps it (`tg::phone_call_json`). */
export interface TelegramState {
  state?: string; access_hash?: string; g_a_hash?: string; g_b?: string; g_a_or_b?: string; fingerprint?: string
  p2p?: boolean; connections?: Connection[]; custom?: string | null; protocol?: string[]; emojis?: string
}
interface Connection { ip: string; ipv6: string; port: number; username: string; password: string; turn: boolean; stun: boolean }
interface Settings { shouldUseSctp?: boolean; sctpInitTimeoutMs?: number; sctpCookieTimeoutMs?: number; sctpMaxBackoffMs?: number }

/** The protocol Demido speaks: tgcalls 13.0.0's, as Telegram Web A does. */
const LIBRARY_VERSION = '13.0.0'
const enc = encodeURIComponent
const table = { data: EMOJI_DATA, offsets: EMOJI_OFFSETS }
const unb64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0))
const b64 = (b: Uint8Array) => { let s = ''; for (const x of b) s += String.fromCharCode(x); return btoa(s) }
const setTimer = (callback: () => void, ms: number) => { const t = window.setTimeout(callback, ms); return () => window.clearTimeout(t) }
const socketUrl = (path: string) => `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/v1${path}`

/** Telegram's settings for calls, from its JSON (as Telegram Web A reads them). */
function settingsOf(json: string | null | undefined): Settings {
  try {
    const p = JSON.parse(json ?? '') as Record<string, unknown>
    const n = (k: string) => (typeof p[k] === 'number' ? (p[k] as number) : undefined)
    return { shouldUseSctp: typeof p.network_signaling_nosctp === 'boolean' ? !p.network_signaling_nosctp : undefined, sctpInitTimeoutMs: n('network_sctp_t1_init_ms'), sctpCookieTimeoutMs: n('network_sctp_t1_cookie_ms'), sctpMaxBackoffMs: n('network_sctp_max_backoff_ms') }
  } catch {
    return {}
  }
}

/** Telegram's TURN and STUN servers for a call, as WebRTC takes them; STUN only when the two may connect straight. */
function iceServers(connections: Connection[], p2p: boolean): RTCIceServer[] {
  const url = (protocol: string, host: string, port: number) => `${protocol}:${host.includes(':') && !host.startsWith('[') ? `[${host}]` : host}:${port}`
  return connections.flatMap(({ ip, ipv6, port, username, password, turn, stun }) => {
    const hosts = ipv6 ? [ip, ipv6] : [ip]
    const urls = [...(turn ? hosts.map((h) => url('turn', h, port)) : []), ...(stun && p2p ? hosts.map((h) => url('stun', h, port)) : [])]
    return urls.length ? [{ urls, username, credential: password }] : []
  })
}

async function dhOf(account: string) {
  const dh = await coreGet<{ g: number; p: string; random: string }>(`/linked/${enc(account)}/calls/dh`)
  return { g: dh.g, p: unb64(dh.p), random: unb64(dh.random) }
}

/** A Telegram call this window runs. */
export class TelegramCall {
  private exchange: CallKeyExchange
  private p2p?: P2pCall
  private channel?: SignalingChannel<P2pMessage>
  private socket?: WebSocket
  private early: Uint8Array<ArrayBuffer>[] = []
  private received = Promise.resolve()
  private confirming = false
  private starting = false
  private ended = false
  private said: { connection?: string; camera?: string } = {}
  private audio = new Audio()
  private why: string | undefined
  private notice: string | null = null
  emojis?: string
  streams: P2pCallStreams = {}
  /** Something to show changed: the emojis, a picture, the connection. */
  onShow?: () => void

  private constructor(public account: string, public id: string, public outgoing: boolean, private video: boolean, exchange?: CallKeyExchange) {
    this.exchange = exchange ?? new CallKeyExchange(outgoing)
    this.audio.autoplay = true
    void throughSpeaker(this.audio)
  }

  private get base() {
    return `/linked/${enc(this.account)}/calls/${enc(this.id)}`
  }

  /** The person calls someone: the window's half of the key made, its hash given to Telegram. */
  static async place<C extends { id: string }>(account: string, chat: string, video: boolean): Promise<{ call: C; engine: TelegramCall }> {
    const exchange = new CallKeyExchange(true)
    const gAHash = await exchange.requestCall(await dhOf(account))
    const call = await coreSend<C>('POST', `/linked/${enc(account)}/chats/${enc(chat)}/call${video ? '?video=true' : ''}`, { g_a_hash: b64(gAHash) })
    return { call, engine: new TelegramCall(account, call.id, true, video, exchange) }
  }

  /** The person answers a call ringing: the window's half of the key, bound to the caller's promise (its hash). */
  static async answer(account: string, id: string, telegram: TelegramState, video: boolean): Promise<TelegramCall> {
    if (!telegram.g_a_hash) throw new Error('Telegram gave no key for this call.')
    const engine = new TelegramCall(account, id, false, video)
    const gB = engine.exchange.acceptCall(await dhOf(account), unb64(telegram.g_a_hash))
    await coreSend('POST', `${engine.base}/answer${video ? '?video=true' : ''}`, { g_b: b64(gB) })
    return engine
  }

  /** What Telegram says of the call now: the other side answered (the caller confirms), or the call is ready (both
   * check the key and start). */
  async update(t: TelegramState | null | undefined) {
    if (this.ended || !t) return
    if ((t.state === 'accepted' || t.state === 'active') && t.protocol && !t.protocol.includes(LIBRARY_VERSION)) {
      throw new Error('The other side\'s Telegram app makes calls another way; it may be too old.')
    }
    if (this.outgoing && t.state === 'accepted' && t.g_b && !this.confirming) {
      this.confirming = true
      const { gA, keyFingerprint, emojis } = await this.exchange.confirmCall({ peerValue: unb64(t.g_b), emojiTable: table })
      this.emojis = emojis
      this.onShow?.()
      await coreSend('POST', `${this.base}/confirm`, { g_a: b64(gA), fingerprint: keyFingerprint })
      void coreSend('PUT', `${this.base}/seen`, { emojis }).catch(() => {})
    }
    if (t.state === 'active' && t.connections && !this.starting) {
      this.starting = true
      await this.start(t)
    }
  }

  private async start(t: TelegramState) {
    const server = await coreGet<{ data?: string }>(`/linked/${enc(this.account)}/calls/config`).catch(() => ({ data: undefined }))
    const settings = { shouldUseSctp: true, ...strip(settingsOf(server.data)), ...strip(settingsOf(t.custom)) }
    if (!t.fingerprint) throw new Error('Telegram gave no fingerprint for the call\'s key.')
    if (this.outgoing) {
      this.exchange.verifyKeyFingerprint(t.fingerprint)
    } else {
      if (!t.g_a_or_b) throw new Error('Telegram gave no key for this call.')
      const { emojis } = await this.exchange.confirmCall({ peerValue: unb64(t.g_a_or_b), emojiTable: table, expectedKeyFingerprint: t.fingerprint })
      this.emojis = emojis
      this.onShow?.()
      void coreSend('PUT', `${this.base}/seen`, { emojis }).catch(() => {})
    }
    const key = this.exchange.getVerifiedKey()
    if (!key || this.ended) return
    const p2p = !!t.p2p
    this.p2p = new P2pCall({
      isOutgoing: this.outgoing,
      isVideo: this.outgoing && this.video,
      iceServers: iceServers(t.connections ?? [], p2p),
      iceTransportPolicy: p2p ? 'all' : 'relay',
      setTimer,
      onMessage: (m) => { void this.channel?.send(m).catch(() => {}) },
      onStateChange: (s) => this.changed(s),
    })
    this.channel = new SignalingChannel<P2pMessage>({
      key,
      isOutgoing: this.outgoing,
      shouldUseSctp: settings.shouldUseSctp,
      sctpTimeouts: { initMs: settings.sctpInitTimeoutMs, cookieMs: settings.sctpCookieTimeoutMs, maxBackoffMs: settings.sctpMaxBackoffMs },
      setTimer,
      onPacket: (packet) => this.sendPacket(packet),
    })
    this.connect()
    await this.p2p.start()
    this.heard()
    this.onShow?.()
    if (!this.outgoing && this.video && !this.ended) await this.p2p.setVideoSource('camera').catch(() => undefined)
  }

  /** Again when it breaks and the call goes on: the core keeps a call a few seconds for the window that runs it. */
  private connect() {
    if (this.ended) return
    const socket = new WebSocket(socketUrl(`${this.base}/signaling`))
    socket.binaryType = 'arraybuffer'
    let over = false
    socket.onopen = () => { this.early.splice(0).forEach((p) => socket.send(p)) }
    socket.onclose = () => { if (!over && !this.ended) window.setTimeout(() => this.connect(), 1000) }
    socket.onmessage = (m) => {
      if (typeof m.data === 'string') { over = true; return }
      const packet = new Uint8Array(m.data as ArrayBuffer)
      // In order, one after another: the channel decrypts each before the next.
      this.received = this.received.then(async () => {
        const messages = await this.channel?.receive(packet)
        messages?.forEach((message) => this.p2p?.receiveMessage(message))
      }).catch(() => {})
    }
    this.socket = socket
  }

  private sendPacket(packet: Uint8Array<ArrayBuffer>) {
    if (this.socket?.readyState === WebSocket.OPEN) this.socket.send(packet)
    else if (this.early.length < 64) this.early.push(packet)
  }

  private changed(state: P2pCallState) {
    if (!this.p2p) return
    this.heard()
    const streams = this.p2p.getStreams()
    if (streams.remoteAudio !== this.streams.remoteAudio) {
      this.audio.srcObject = streams.remoteAudio ?? null
      void this.audio.play().catch(() => {})
    }
    this.streams = streams
    const camera = state.remote ? ({ active: 'on', suspended: 'paused', inactive: 'off' } as const)[state.remote.videoState] : undefined
    const seen: Record<string, string> = {}
    if (state.connection !== this.said.connection && state.connection !== 'connecting') seen.connection = state.connection
    if (camera && camera !== this.said.camera) seen.their_camera = camera
    this.said = { connection: state.connection, camera: camera ?? this.said.camera }
    if (Object.keys(seen).length) void coreSend('PUT', `${this.base}/seen`, seen).catch(() => {})
    this.onShow?.()
  }

  /** The microphone is not open, and was wanted: the other side hears nothing. */
  get silent() {
    return !!this.p2p?.getNoMicrophone()
  }

  /** Unmuting also asks again for a microphone that could not be opened. */
  async setMuted(muted: boolean) {
    // Asked for again by the person: said again if it still cannot be.
    if (!muted) this.why = undefined
    await this.p2p?.setMuted(muted)
    this.heard()
    this.onShow?.()
  }

  /** Said once each time it changes. */
  private heard() {
    const why = this.p2p?.getNoMicrophone()
    if (why === this.why) return
    this.why = why
    if (this.notice) dismissToast(this.notice)
    this.notice = why ? toast(`The other side cannot hear you: the microphone is not open. ${why}`, undefined, 'task-failed') : null
  }

  async setCamera(on: boolean) {
    await this.p2p?.setVideoSource(on ? 'camera' : 'none')
    this.streams = this.p2p?.getStreams() ?? this.streams
    this.onShow?.()
  }

  stop() {
    this.ended = true
    this.p2p?.destroy()
    this.channel?.destroy()
    this.socket?.close()
    this.exchange.destroy()
    this.audio.pause()
    this.audio.srcObject = null
  }
}

function strip<T extends object>(o: T): Partial<T> {
  return Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined)) as Partial<T>
}
