/* Voice and video calls through the person's WhatsApp (DECISIONS G42, G46): a card that rings wherever the person
   is in Demido, with Answer and Decline (and, for a video call, Answer with video); the call itself, with how long it
   has gone, Mute, the camera and Hang up; a call the person starts from a chat, by voice or with video. The window
   that answers or starts a call carries it: the microphone, echo-cancelled by the browser, brought to 16 kHz by the
   same worklet as voice mode, and the other side's voice played as it comes; for video, the camera encoded to H.264
   (WhatsApp's own codec, Constrained Baseline) and the other side's pictures decoded, both with the browser's
   WebCodecs, in a panel of their own. Another window shows the call without its sound or pictures.

   Telegram's calls (DECISIONS G49) are run here too, as Telegram Web A runs them (tgcalls/telegramCall): the key
   exchange, its four emojis, the encrypted signaling and the call itself over WebRTC, the voice and the cameras
   included. The card is the same. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Maximize2, Mic, MicOff, Minimize2, Phone, PhoneOff, Video, VideoOff } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent, onMissed } from '@/data/core'
import { dismissToast, toast } from '@/data/toasts'
import { openMicrophone, throughSpeaker } from '@/data/voice'
import { Button, Icon, Tip } from '@/ui'
import { length } from '@/ui/format'
import { TelegramCall, type TelegramState } from './tgcalls/telegramCall'
import { CallWindow } from './call-window'
import { Picture } from './picture'
import './calls.css'

export interface Call {
  account: string; service?: string; telegram?: TelegramState | null; id: string; chat: string; name: string; state: 'ringing' | 'calling' | 'connecting' | 'connected' | 'ended'; incoming: boolean; video: boolean; at: number
  connected_at: number | null; muted: boolean; camera: boolean; their_camera: 'off' | 'on' | 'paused' | 'asked' | 'declined'; problem: string | null; why: string | null
  /** A window carries its sound now; not said by a core older than this. */
  window?: boolean
}

const enc = encodeURIComponent
const base = (account: string, call: string) => `/linked/${enc(account)}/calls/${enc(call)}`
const socketUrl = (path: string) => `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/v1${path}`
const RATE = 16000

/** The calls this window carries the sound and pictures of, by `account/call`. Known again after the page is loaded again:
    the call went on meanwhile, and its sound goes on with it. */
const carried = new Set<string>()
const KEPT = 'demido.calls'
const before = new Set<string>()
try { for (const key of JSON.parse(sessionStorage.getItem(KEPT) ?? '[]') as string[]) before.add(key) } catch { /* nothing kept, or not allowed here */ }
const keep = () => { try { sessionStorage.setItem(KEPT, JSON.stringify([...carried])) } catch { /* not allowed here */ } }
const carry = (key: string) => { carried.add(key); keep() }
const release = (key: string) => { carried.delete(key); keep() }
// Closing the page ends a call in it: the browser asks first.
if (typeof window !== 'undefined') window.addEventListener('beforeunload', (e) => { if (carried.size) e.preventDefault() })
const keyOf = (c: { account: string; id: string }) => `${c.account}/${c.id}`
const wanting = new Set<(c: Call) => void>()
/** A camera opened before its call was known here (a video call starting, or answered with video). */
const opened = new Map<string, MediaStream>()
/** The Telegram calls this window runs (G49). */
const telegramCalls = new Map<string, TelegramCall>()

/* ---- Video: WhatsApp's H.264, through WebCodecs ---- */

/** H.264 Constrained Baseline, level 3.1: what WhatsApp's calls send and take. */
const CODEC = 'avc1.42E01F'
const FPS = 15
/** A whole picture every two seconds, so the other side recovers from a picture lost. */
const KEY_EVERY = FPS * 2
const BITRATE = 600_000

let able: Promise<{ show: boolean; send: boolean }> | null = null
/** Whether this browser can carry WhatsApp's video: decode H.264 to show the other side, encode it to send the camera.
    Asked only for a call: never as a window opens (CallLayer says why). */
export function videoAble() {
  able ??= (async () => {
    const show = typeof VideoDecoder !== 'undefined' && !!(await VideoDecoder.isConfigSupported({ codec: CODEC, optimizeForLatency: true }).catch(() => null))?.supported
    const send = typeof VideoEncoder !== 'undefined' && !!navigator.mediaDevices?.getUserMedia
      && !!(await VideoEncoder.isConfigSupported({ codec: CODEC, width: 640, height: 480, framerate: FPS, bitrate: BITRATE, latencyMode: 'realtime', avc: { format: 'annexb' } }).catch(() => null))?.supported
    return { show, send }
  })()
  return able
}

/** The person's camera, asked for at a call's size; null (and said why) when it cannot be opened. */
async function openCamera(): Promise<MediaStream | null> {
  if (!(await videoAble()).send) {
    toast('This browser cannot send video: it has no H.264 encoder for WebCodecs.', undefined, 'task-failed')
    return null
  }
  try {
    return await navigator.mediaDevices.getUserMedia({ video: { width: { ideal: 640 }, height: { ideal: 480 }, frameRate: { ideal: FPS } } })
  } catch (e) {
    toast(`The camera could not be opened: ${(e as Error).message}.`, undefined, 'task-failed')
    return null
  }
}

/** Chromium's reader of a camera's frames, which goes on while the window is hidden; not in every browser. */
type Processor = new (init: { track: MediaStreamTrack }) => { readable: ReadableStream<VideoFrame> }

/** One call's pictures: the other side's decoded onto a canvas, the person's camera encoded and sent. */
class Pictures {
  private socket: WebSocket
  private decoder: VideoDecoder | null = null
  private waitingKey = true
  private orientation = 0
  private canvas: HTMLCanvasElement | null = null
  private preview: HTMLVideoElement | null = null
  private encoder: VideoEncoder | null = null
  private stopTaking: (() => void) | null = null
  stream: MediaStream | null = null
  /** A picture of the other side was shown: the panel stops saying it waits. */
  seen: (() => void) | null = null

  constructor(call: Call) {
    this.socket = new WebSocket(socketUrl(`${base(call.account, call.id)}/video`))
    this.socket.binaryType = 'arraybuffer'
    this.socket.onmessage = (m) => { if (typeof m.data !== 'string') this.heard(new Uint8Array(m.data as ArrayBuffer)) }
  }

  /** Where the pictures go: the other side's canvas, the person's preview. */
  attach(canvas: HTMLCanvasElement | null, preview: HTMLVideoElement | null) {
    this.canvas = canvas
    this.preview = preview
    if (preview) preview.srcObject = this.stream
  }

  /** `[keyframe][orientation]` then one access unit. A decoder starts, and starts again after an error, on a whole picture. */
  private heard(data: Uint8Array) {
    if (data.length < 3 || typeof VideoDecoder === 'undefined') return
    const key = data[0] === 1
    if (this.waitingKey && !key) return
    if (!this.decoder || this.decoder.state === 'closed') {
      this.decoder = new VideoDecoder({ output: (f) => this.draw(f), error: () => { this.waitingKey = true; this.decoder = null } })
      this.decoder.configure({ codec: CODEC, optimizeForLatency: true })
    }
    this.waitingKey = false
    this.orientation = data[1] & 3
    try {
      this.decoder.decode(new EncodedVideoChunk({ type: key ? 'key' : 'delta', timestamp: Math.round(performance.now() * 1000), data: data.subarray(2) }))
    } catch {
      this.waitingKey = true
    }
  }

  /** A picture drawn turned as the other side's phone is held, in quarter turns clockwise. */
  private draw(frame: VideoFrame) {
    const c = this.canvas
    const g = c?.getContext('2d')
    if (!c || !g) { frame.close(); return }
    const [w, h] = [frame.displayWidth, frame.displayHeight]
    const turned = this.orientation % 2 === 1
    const [cw, ch] = turned ? [h, w] : [w, h]
    if (c.width !== cw || c.height !== ch) { c.width = cw; c.height = ch }
    g.save()
    g.translate(cw / 2, ch / 2)
    g.rotate((this.orientation * Math.PI) / 2)
    g.drawImage(frame, -w / 2, -h / 2)
    g.restore()
    frame.close()
    this.seen?.()
  }

  /** The person's camera, encoded at its own size (at most 1280 × 720, the level's), 15 pictures a second. */
  send(stream: MediaStream) {
    this.unsend()
    this.stream = stream
    if (this.preview) this.preview.srcObject = stream
    const track = stream.getVideoTracks()[0]
    if (!track) return
    let size: { w: number; h: number } | null = null
    let n = 0
    let last = -Infinity
    const encoder = new VideoEncoder({
      output: (chunk) => {
        const out = new Uint8Array(chunk.byteLength + 1)
        out[0] = chunk.type === 'key' ? 1 : 0
        chunk.copyTo(out.subarray(1))
        if (this.socket.readyState === WebSocket.OPEN) this.socket.send(out)
      },
      error: (e) => { toast(`The camera's video stopped: ${e.message}.`, undefined, 'task-failed'); this.unsend() },
    })
    this.encoder = encoder
    let fitter: OffscreenCanvas | null = null
    const take = (frame: VideoFrame) => {
      const t = frame.timestamp
      // At 15 a second, and none while the encoder or the network is behind: a call is live, not kept.
      if (encoder.state === 'closed' || t - last < 1e6 / FPS - 4000 || encoder.encodeQueueSize > 2 || this.socket.bufferedAmount > 1 << 20) { frame.close(); return }
      last = t
      if (!size) {
        const scale = Math.min(1, Math.sqrt((1280 * 720) / (frame.displayWidth * frame.displayHeight)))
        size = { w: Math.floor((frame.displayWidth * scale) / 2) * 2, h: Math.floor((frame.displayHeight * scale) / 2) * 2 }
        encoder.configure({ codec: CODEC, width: size.w, height: size.h, framerate: FPS, bitrate: BITRATE, latencyMode: 'realtime', avc: { format: 'annexb' } })
      }
      let picture = frame
      if (frame.displayWidth !== size.w || frame.displayHeight !== size.h) {
        fitter ??= new OffscreenCanvas(size.w, size.h)
        fitter.getContext('2d')?.drawImage(frame, 0, 0, size.w, size.h)
        picture = new VideoFrame(fitter, { timestamp: t })
        frame.close()
      }
      encoder.encode(picture, { keyFrame: n % KEY_EVERY === 0 })
      picture.close()
      n++
    }
    const Reader = (window as unknown as { MediaStreamTrackProcessor?: Processor }).MediaStreamTrackProcessor
    if (Reader) {
      const reader = new Reader({ track }).readable.getReader()
      let going = true
      void (async () => {
        while (going) {
          const { value, done } = await reader.read().catch(() => ({ value: undefined, done: true }))
          if (done || !value) break
          if (going) take(value)
          else value.close()
        }
      })()
      this.stopTaking = () => { going = false; void reader.cancel().catch(() => {}) }
    } else {
      // Elsewhere, from a video element, a picture each time it shows one.
      const video = document.createElement('video')
      video.muted = true
      video.playsInline = true
      video.srcObject = stream
      void video.play().catch(() => {})
      let handle = 0
      const each = () => {
        if (video.readyState >= 2) take(new VideoFrame(video, { timestamp: Math.round(performance.now() * 1000) }))
        handle = video.requestVideoFrameCallback(each)
      }
      handle = video.requestVideoFrameCallback(each)
      this.stopTaking = () => { video.cancelVideoFrameCallback(handle); video.srcObject = null }
    }
  }

  /** The camera off: nothing more sent, the camera's light out. */
  unsend() {
    this.stopTaking?.()
    this.stopTaking = null
    if (this.encoder && this.encoder.state !== 'closed') this.encoder.close()
    this.encoder = null
    this.stream?.getTracks().forEach((t) => t.stop())
    this.stream = null
    if (this.preview) this.preview.srcObject = null
  }

  stop() {
    this.unsend()
    if (this.decoder && this.decoder.state !== 'closed') this.decoder.close()
    this.socket.close()
  }
}

/** The person calls someone from a chat, by voice or with the camera on: this window carries it. */
export async function startCall(account: string, chat: string, video = false, service = 'whatsapp') {
  if (service === 'telegram') {
    try {
      const { call, engine } = await TelegramCall.place<Call>(account, chat, video)
      carry(keyOf(call))
      telegramCalls.set(keyOf(call), engine)
      wanting.forEach((w) => w(call))
    } catch (e) {
      toast(`The call did not start. ${(e as Error).message}`, undefined, 'task-failed')
    }
    return
  }
  const stream = video ? await openCamera() : null
  if (video && !stream) return
  try {
    const c = await coreSend<Call>('POST', `/linked/${enc(account)}/chats/${enc(chat)}/call${video ? '?video=true' : ''}`)
    carry(keyOf(c))
    if (stream) opened.set(keyOf(c), stream)
    wanting.forEach((w) => w(c))
  } catch (e) {
    stream?.getTracks().forEach((t) => t.stop())
    toast(`The call did not start. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/** One call's sound: the microphone out, the other side in. */
class Sound {
  private socket: WebSocket | null = null
  private capture: AudioContext | null = null
  private play: AudioContext | null = null
  private stream: MediaStream | null = null
  private next = 0
  private ended = false
  private opening = false
  private notice: string | null = null
  muted = false
  /** The microphone is not open, and was wanted: the other side hears nothing. */
  silent = false

  /** `told`: whether the microphone is open has changed. `taken`: another window carries the call from now on. */
  constructor(private call: Call, private told: () => void, private taken: () => void) {}

  /** The other side first: they are heard while the browser still asks about the microphone. */
  start() {
    this.play = new AudioContext()
    void throughSpeaker(this.play)
    this.connect()
    return this.listen()
  }

  /** Again when it breaks and the call goes on: the core keeps a call a few seconds for the window that carries it. */
  private connect() {
    if (this.ended) return
    const socket = new WebSocket(socketUrl(`${base(this.call.account, this.call.id)}/voice`))
    socket.binaryType = 'arraybuffer'
    this.socket = socket
    let over = false
    socket.onmessage = (m) => {
      if (typeof m.data !== 'string') return this.hear(m.data as ArrayBuffer)
      over = true
      if (m.data.includes('"taken"')) this.taken()
    }
    socket.onclose = () => { if (!over && !this.ended) window.setTimeout(() => this.connect(), 1000) }
  }

  /** Opens the microphone; again when it could not be, or went away, and the person presses its button. */
  async listen() {
    if (this.stream || this.opening || this.ended) return
    this.opening = true
    try {
      const stream = await openMicrophone(() => this.ended)
      if (!stream) return
      this.stream = stream
      for (const track of stream.getTracks()) track.addEventListener('ended', () => this.deaf(`The microphone went away. ${this.call.name} cannot hear you.`))
      const capture = this.capture = new AudioContext()
      await capture.audioWorklet.addModule('/voice-capture.js')
      if (this.ended || this.capture !== capture) return
      const worklet = new AudioWorkletNode(capture, 'demido-capture')
      capture.createMediaStreamSource(stream).connect(worklet)
      worklet.port.onmessage = (e: MessageEvent<{ pcm: ArrayBuffer }>) => {
        if (!this.muted && this.socket?.readyState === WebSocket.OPEN) this.socket.send(e.data.pcm)
      }
      this.heard()
      this.silent = false
      this.told()
    } catch (e) {
      if (this.ended) return
      this.deaf(`The microphone could not be opened, so ${this.call.name} cannot hear you. ${(e as Error).message}`)
    } finally {
      this.opening = false
    }
  }

  private deaf(why: string) {
    this.shut()
    this.heard()
    this.notice = toast(why, undefined, 'task-failed')
    this.silent = true
    this.told()
  }

  /** What was said about the microphone is no longer so. */
  private heard() {
    if (this.notice) dismissToast(this.notice)
    this.notice = null
  }

  private shut() {
    this.stream?.getTracks().forEach((t) => t.stop())
    void this.capture?.close().catch(() => {})
    this.stream = null; this.capture = null
  }

  /** The other side's voice, played after what is queued, a little behind to ride out the network. */
  private hear(data: ArrayBuffer) {
    if (!this.play) return
    const pcm = new Int16Array(data)
    const buffer = this.play.createBuffer(1, pcm.length, RATE)
    const ch = buffer.getChannelData(0)
    for (let i = 0; i < pcm.length; i++) ch[i] = pcm[i] / 32768
    const node = this.play.createBufferSource()
    node.buffer = buffer
    node.connect(this.play.destination)
    const now = this.play.currentTime
    // Far behind (a pause in the network): start again close to now rather than keep the delay.
    if (this.next < now || this.next > now + 0.5) this.next = now + 0.08
    node.start(this.next)
    this.next += buffer.duration
  }

  stop() {
    this.ended = true
    this.shut()
    this.heard()
    this.socket?.close()
    void this.play?.close().catch(() => {})
    this.socket = null; this.play = null
  }
}

/** A soft ring while a call rings: two tones, a second on and two off. */
function useRing(on: boolean) {
  useEffect(() => {
    if (!on) return
    const ctx = new AudioContext()
    void throughSpeaker(ctx)
    void ctx.resume().catch(() => {})
    const gain = ctx.createGain()
    gain.gain.value = 0
    gain.connect(ctx.destination)
    for (const f of [440, 480]) {
      const o = ctx.createOscillator()
      o.frequency.value = f
      o.connect(gain)
      o.start()
    }
    const ring = () => {
      const t = ctx.currentTime
      gain.gain.cancelScheduledValues(t)
      gain.gain.setValueAtTime(0, t)
      gain.gain.linearRampToValueAtTime(0.06, t + 0.05)
      gain.gain.setValueAtTime(0.06, t + 0.95)
      gain.gain.linearRampToValueAtTime(0, t + 1)
    }
    ring()
    const timer = window.setInterval(ring, 3000)
    return () => { window.clearInterval(timer); void ctx.close().catch(() => {}) }
  }, [on])
}

/** A video call's pictures: the other side's, large, and the person's own in a corner, mirrored as in a mirror. */
function VideoPanel({ call, pictures, canShow }: { call: Call; pictures: Pictures; canShow: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const preview = useRef<HTMLVideoElement>(null)
  const [seen, setSeen] = useState(false)
  const [large, setLarge] = useState(false)
  useEffect(() => {
    pictures.attach(canvas.current, preview.current)
    pictures.seen = () => setSeen(true)
    return () => { pictures.attach(null, null); pictures.seen = null }
  }, [pictures])
  useEffect(() => { if (call.their_camera !== 'on') setSeen(false) }, [call.their_camera])
  const theirs = call.their_camera === 'on' || call.their_camera === 'paused'
  const waiting = !canShow ? 'This browser cannot show H.264 video.'
    : call.their_camera === 'paused' ? `${call.name}'s camera is paused`
    : !theirs ? `${call.name}'s camera is off`
    : !seen ? 'Waiting for the picture…' : null
  return (
    <section className="call-video" data-large={large || undefined} aria-label={`Video with ${call.name}`}>
      <canvas ref={canvas} className="call-video__theirs" hidden={!seen || !theirs} />
      {waiting && <p className="call-video__waiting">{waiting}</p>}
      <video ref={preview} className="call-video__mine" muted playsInline autoPlay hidden={!call.camera} aria-label="Your camera" />
      <Tip label={large ? 'Smaller' : 'Larger'}><Button className="call-video__size" size="sm" variant="ghost" iconOnly aria-label={large ? 'Smaller' : 'Larger'} onClick={() => setLarge(!large)}><Icon icon={large ? Minimize2 : Maximize2} size="sm" /></Button></Tip>
    </section>
  )
}

/** A Telegram call's pictures, from its WebRTC connection: the other side's, large, and the person's own. */
function TelegramVideo({ call, engine }: { call: Call; engine: TelegramCall }) {
  const theirs = useRef<HTMLVideoElement>(null)
  const mine = useRef<HTMLVideoElement>(null)
  const [large, setLarge] = useState(false)
  const { remoteVideo, ownVideo } = engine.streams
  useEffect(() => { if (theirs.current && theirs.current.srcObject !== (remoteVideo ?? null)) theirs.current.srcObject = remoteVideo ?? null }, [remoteVideo])
  useEffect(() => { if (mine.current && mine.current.srcObject !== (ownVideo ?? null)) mine.current.srcObject = ownVideo ?? null }, [ownVideo])
  const showing = !!remoteVideo && call.their_camera === 'on'
  const waiting = call.their_camera === 'paused' ? `${call.name}'s camera is paused` : !showing ? `${call.name}'s camera is off` : null
  return (
    <section className="call-video" data-large={large || undefined} aria-label={`Video with ${call.name}`}>
      <video ref={theirs} className="call-video__theirs" playsInline autoPlay muted hidden={!showing} />
      {waiting && <p className="call-video__waiting">{waiting}</p>}
      <video ref={mine} className="call-video__mine" muted playsInline autoPlay hidden={!call.camera || !ownVideo} aria-label="Your camera" />
      <Tip label={large ? 'Smaller' : 'Larger'}><Button className="call-video__size" size="sm" variant="ghost" iconOnly aria-label={large ? 'Smaller' : 'Larger'} onClick={() => setLarge(!large)}><Icon icon={large ? Minimize2 : Maximize2} size="sm" /></Button></Tip>
    </section>
  )
}

/** The calls, over every screen. */
export function CallLayer() {
  const [calls, setCalls] = useState<Call[]>([])
  const now = useRef(calls)
  now.current = calls
  const [ended, setEnded] = useState<{ call: Call; at: number } | null>(null)
  const [, tick] = useState(0)
  const [able, setAble] = useState({ show: true, send: true })
  const [notNow, setNotNow] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const sounds = useRef(new Map<string, Sound>())
  const pictures = useRef(new Map<string, Pictures>())
  const [, picturesChanged] = useState(0)
  // Asked once there is a call, not as the window opens: in WebKitGTK (the desktop app on Linux) the question goes to
  // GStreamer, which ended the page's process when it could not make a GL context (2026-12-21, a virtual screen).
  const anyCall = calls.length > 0
  useEffect(() => { if (anyCall) void videoAble().then(setAble) }, [anyCall])
  useEffect(() => {
    /** This window no longer carries a call: it ended, or another has it. */
    const give = (key: string) => {
      sounds.current.get(key)?.stop()
      sounds.current.delete(key)
      pictures.current.get(key)?.stop()
      pictures.current.delete(key)
      opened.get(key)?.getTracks().forEach((t) => t.stop())
      opened.delete(key)
      telegramCalls.get(key)?.stop()
      telegramCalls.delete(key)
      release(key)
      picturesChanged((n) => n + 1)
    }
    const take = (c: Call) => {
      const key = keyOf(c)
      setCalls((all) => (c.state === 'ended' ? all.filter((x) => keyOf(x) !== key) : [...all.filter((x) => keyOf(x) !== key), c]))
      if (c.state === 'ended') {
        give(key)
        setEnded({ call: c, at: Date.now() })
        window.setTimeout(() => setEnded((e) => (e && keyOf(e.call) === key ? null : e)), 2500)
        return
      }
      if (!carried.has(key)) return
      // A Telegram call: its engine takes each step as Telegram says it; it carries its own voice and pictures.
      if (c.service === 'telegram') {
        const engine = telegramCalls.get(key)
        if (engine) {
          engine.onShow = () => picturesChanged((n) => n + 1)
          void engine.update(c.telegram).catch((e: Error) => {
            toast(`The call could not go on. ${e.message}`, undefined, 'task-failed')
            void coreSend('POST', `${base(c.account, c.id)}/hangup`).catch(() => {})
          })
        }
        return
      }
      if (c.state !== 'ringing' && !sounds.current.has(key)) {
        const sound = new Sound(c, () => picturesChanged((n) => n + 1), () => give(key))
        sound.muted = c.muted
        sounds.current.set(key, sound)
        void sound.start()
      }
      // Pictures once the call is a video one, either way; the camera's as the call says it.
      let p = pictures.current.get(key)
      if (!p && c.state !== 'ringing' && (c.camera || c.their_camera === 'on' || c.their_camera === 'paused')) {
        p = new Pictures(c)
        pictures.current.set(key, p)
        picturesChanged((n) => n + 1)
      }
      if (p && c.camera && !p.stream) {
        const stream = opened.get(key)
        opened.delete(key)
        if (stream) p.send(stream)
        else void openCamera().then((s) => { if (s) p.send(s) })
      } else if (p && !c.camera && p.stream) {
        p.unsend()
      }
    }
    void coreGet<Call[]>('/linked/calls').then((all) => {
      setCalls(all)
      for (const c of all) {
        const key = keyOf(c)
        if (!before.delete(key) || carried.has(key) || c.state === 'ringing') continue
        if (c.service !== 'telegram') { carry(key); take(c); continue }
        // The key of a Telegram call was in the page, and nowhere else (G49): it cannot go on.
        void coreSend('POST', `${base(c.account, c.id)}/hangup`).catch(() => {})
        toast(`The call with ${c.name} ended, because this page was loaded again.`, undefined, 'task-failed')
      }
      before.clear()
    }, () => {})
    wanting.add(take)
    const off = onCoreEvent('linked.call', (e) => { if (typeof e.data.id === 'string' && typeof e.data.state === 'string') take(e.data as unknown as Call) })
    // A call's steps are told and not kept: one that ended while the news was away would stay on the screen, its
    // microphone open.
    const offMissed = onMissed(() => void coreGet<Call[]>('/linked/calls').then((all) => {
      const there = new Set(all.map(keyOf))
      for (const c of now.current) if (!there.has(keyOf(c))) take({ ...c, state: 'ended' })
      all.forEach(take)
    }, () => {}))
    const timer = window.setInterval(() => tick((n) => n + 1), 1000)
    const held = { sounds: sounds.current, pictures: pictures.current }
    return () => {
      off(); offMissed(); wanting.delete(take); window.clearInterval(timer)
      held.sounds.forEach((s) => s.stop())
      telegramCalls.forEach((t) => t.stop())
      telegramCalls.clear()
      held.pictures.forEach((p) => p.stop())
    }
  }, [])
  const c = calls.find((x) => x.state !== 'ringing') ?? calls[0]
  useRing(!!c && c.state === 'ringing')
  if (!c) {
    if (!ended) return null
    const e = ended.call
    return (
      <div className="call" role="status"><Picture account={e.account} who={e.chat} name={e.name} /><span className="call__who"><strong>{e.name}</strong><span>{e.why === 'missed' ? 'Missed call' : e.connected_at ? `Call ended · ${length((ended.at - e.connected_at) / 1000)}` : e.why === 'declined' ? 'Declined' : 'Call ended'}</span></span></div>
    )
  }
  const key = keyOf(c)
  const here = carried.has(key)
  const shown = (x: Call) => setCalls((all) => all.map((y) => (keyOf(y) === keyOf(x) ? x : y)))
  const act = async (what: 'answer' | 'decline' | 'hangup', video = false) => {
    if (what === 'answer' && c.service === 'telegram') {
      carry(key)
      try {
        const engine = await TelegramCall.answer(c.account, c.id, c.telegram ?? {}, video)
        telegramCalls.set(key, engine)
        engine.onShow = () => picturesChanged((n) => n + 1)
      } catch (e) {
        release(key)
        toast(`Not answered. ${(e as Error).message}`, undefined, 'task-failed')
      }
      return
    }
    if (what === 'answer') {
      // A camera opened first, so a video answer never goes out without one.
      const stream = video ? await openCamera() : null
      if (stream) opened.set(key, stream)
      carry(key)
      video = !!stream
    }
    void coreSend('POST', `${base(c.account, c.id)}/${what}${video ? '?video=true' : ''}`).catch((e: Error) => {
      if (what === 'answer') { release(key); opened.get(key)?.getTracks().forEach((t) => t.stop()); opened.delete(key) }
      toast(`Not done. ${e.message}`, undefined, 'task-failed')
    })
  }
  const silent = here && !!(sounds.current.get(key)?.silent ?? telegramCalls.get(key)?.silent)
  const mute = () => {
    const sound = sounds.current.get(key)
    // One that is not open is asked for again, not muted.
    const muted = !silent && !c.muted
    if (sound) sound.muted = muted
    if (silent) void sound?.listen()
    void telegramCalls.get(key)?.setMuted(muted)
    if (muted !== c.muted) void coreSend<Call>('PUT', `${base(c.account, c.id)}/mute`, { muted }).then(shown, () => {})
  }
  const camera = async (on: boolean) => {
    if (busy) return
    setBusy(true)
    try {
      const engine = telegramCalls.get(key)
      if (engine) {
        await engine.setCamera(on)
      } else if (on) {
        const stream = await openCamera()
        if (!stream) return
        opened.set(key, stream)
      }
      shown(await coreSend<Call>('PUT', `${base(c.account, c.id)}/camera`, { on }))
    } catch (e) {
      opened.get(key)?.getTracks().forEach((t) => t.stop())
      opened.delete(key)
      toast(`The camera was not turned ${on ? 'on' : 'off'}. ${(e as Error).message}`, undefined, 'task-failed')
    } finally {
      setBusy(false)
    }
  }
  const kind = c.video ? 'video call' : 'voice call'
  const said = c.state === 'ringing' ? `${c.service === 'telegram' ? 'Telegram' : 'WhatsApp'} ${kind}` : c.state === 'calling' ? 'Calling…' : c.connected_at ? length((Date.now() - c.connected_at) / 1000) : 'Connecting…'
  const asking = here && c.state === 'connected' && c.their_camera === 'asked' && !c.camera && notNow !== key
  const p = pictures.current.get(key)
  const going = c.state === 'connected' || c.state === 'calling' || c.state === 'connecting'
  const engine = telegramCalls.get(key)
  const emojis = engine?.emojis ?? c.telegram?.emojis
  const canSend = engine ? !!navigator.mediaDevices?.getUserMedia : able.send
  const card = (more?: ReactNode) => (
      <div className="call" role="dialog" aria-label={`Call with ${c.name}`} data-state={c.state}>
        <Picture account={c.account} who={c.chat} name={c.name} />
        <span className="call__who">
          <strong>{c.name}</strong>
          <span>
            {said}
            {here || c.state === 'ringing' ? '' : c.window === false ? ' · its window was closed' : ' · in another window'}
            {c.their_camera === 'declined' && !c.camera ? ' · video declined' : ''}
            {c.problem ? ` · ${c.problem}` : ''}
          </span>
          {silent && going && <span className="call__asks">{c.name} cannot hear you: your microphone is off</span>}
          {asking && <span className="call__asks">{c.name} asks to turn on video</span>}
          {emojis && c.state !== 'ringing' && <Tip label={`If ${c.name} sees these four too, no one stands between you: the call is encrypted end to end.`}><span className="call__emojis" aria-label={`The call's key: ${emojis}`}>{emojis}</span></Tip>}
        </span>
        {c.state === 'ringing' ? (
          <span className="call__acts">
            <Button size="sm" variant="danger" onClick={() => void act('decline')}><Icon icon={PhoneOff} size="sm" />Decline</Button>
            {c.video && (c.service === 'telegram' ? !!navigator.mediaDevices?.getUserMedia : able.send) ? (
              <>
                <Button size="sm" onClick={() => void act('answer')}><Icon icon={Phone} size="sm" />Voice only</Button>
                <Button size="sm" variant="primary" onClick={() => void act('answer', true)}><Icon icon={Video} size="sm" />Answer</Button>
              </>
            ) : (
              <Button size="sm" variant="primary" onClick={() => void act('answer')}><Icon icon={Phone} size="sm" />Answer</Button>
            )}
          </span>
        ) : asking ? (
          <span className="call__acts">
            <Button size="sm" variant="ghost" onClick={() => setNotNow(key)}>Not now</Button>
            <Button size="sm" variant="primary" disabled={busy || !canSend} onClick={() => void camera(true)}><Icon icon={Video} size="sm" />Turn on camera</Button>
          </span>
        ) : (
          <span className="call__acts">
            {(c.state === 'connected' || (silent && going)) && (
              <Tip label={silent ? 'Turn on the microphone' : c.muted ? 'Unmute' : 'Mute'}>
                <Button size="sm" variant="ghost" iconOnly pressed={c.muted || silent} aria-label={silent ? 'Turn on the microphone' : c.muted ? 'Unmute' : 'Mute'} onClick={mute}><Icon icon={c.muted || silent ? MicOff : Mic} size="sm" /></Button>
              </Tip>
            )}
            {!here && going && c.service !== 'telegram' && <Button size="sm" onClick={() => { carry(key); wanting.forEach((w) => w(c)) }}>Continue here</Button>}
            {here && going && (
              <Tip label={!canSend ? 'This browser cannot send video' : c.camera ? 'Turn off camera' : c.video || engine ? 'Turn on camera' : 'Ask to turn this into a video call'}>
                <Button size="sm" variant="ghost" iconOnly pressed={c.camera} disabled={busy || (!canSend && !c.camera)} aria-label={c.camera ? 'Turn off camera' : 'Turn on camera'} onClick={() => void camera(!c.camera)}><Icon icon={c.camera ? Video : VideoOff} size="sm" /></Button>
              </Tip>
            )}
            <Button size="sm" variant="danger" onClick={() => void act('hangup')}><Icon icon={PhoneOff} size="sm" />{c.state === 'calling' ? 'Stop' : 'Hang up'}</Button>
          </span>
        )}
        {more}
      </div>
  )
  // One that rings is a question, over everything; one that goes on here is a window (I45).
  if (!here || !going) return card()
  const video = p ? <VideoPanel key={key} call={c} pictures={p} canShow={able.show} />
    : engine && (c.camera || c.their_camera === 'on' || c.their_camera === 'paused') ? <TelegramVideo key={key} call={c} engine={engine} /> : null
  return <CallWindow key={key} name={c.name} service={c.service ?? 'whatsapp'} card={card} video={video} />
}
