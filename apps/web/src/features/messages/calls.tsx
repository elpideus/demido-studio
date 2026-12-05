/* Voice calls through the person's WhatsApp (DECISIONS G42): a card that rings wherever the person is in Demido,
   with Answer and Decline; the call itself, with how long it has gone, Mute and Hang up; a call the person starts
   from a chat. The window that answers or starts a call carries its sound: the microphone, echo-cancelled by the
   browser, brought to 16 kHz by the same worklet as voice mode, and the other side's voice played as it comes.
   Another window shows the call without its sound. */
import { useEffect, useRef, useState } from 'react'
import { Mic, MicOff, Phone, PhoneOff } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { toast } from '@/data/store'
import { Button, Icon } from '@/ui'

export interface Call { account: string; id: string; chat: string; name: string; state: 'ringing' | 'calling' | 'connected' | 'ended'; incoming: boolean; video: boolean; at: number; connected_at: number | null; muted: boolean; why: string | null }

const enc = encodeURIComponent
const base = (account: string, call: string) => `/linked/${enc(account)}/calls/${enc(call)}`
const RATE = 16000

/** The calls this window carries the sound of, by `account/call`. */
const carried = new Set<string>()
const keyOf = (c: { account: string; id: string }) => `${c.account}/${c.id}`
const wanting = new Set<(c: Call) => void>()

/** The person calls someone from a chat: this window carries its sound. */
export async function startCall(account: string, chat: string) {
  try {
    const c = await coreSend<Call>('POST', `/linked/${enc(account)}/chats/${enc(chat)}/call`)
    carried.add(keyOf(c))
    wanting.forEach((w) => w(c))
  } catch (e) { toast(`The call did not start. ${(e as Error).message}`, undefined, 'task-failed') }
}

/** One call's sound: the microphone out, the other side in. */
class Sound {
  private socket: WebSocket | null = null
  private capture: AudioContext | null = null
  private play: AudioContext | null = null
  private stream: MediaStream | null = null
  private next = 0
  muted = false

  async start(call: Call) {
    this.play = new AudioContext()
    try {
      this.stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true, channelCount: 1 } })
    } catch (e) {
      toast(`The microphone could not be opened: ${(e as Error).message}. The other side cannot hear you.`, undefined, 'task-failed')
    }
    const socket = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/v1${base(call.account, call.id)}/voice`)
    socket.binaryType = 'arraybuffer'
    this.socket = socket
    socket.onmessage = (m) => { if (typeof m.data !== 'string') this.hear(m.data as ArrayBuffer) }
    if (this.stream) {
      this.capture = new AudioContext()
      await this.capture.audioWorklet.addModule('/voice-capture.js')
      const worklet = new AudioWorkletNode(this.capture, 'demido-capture')
      this.capture.createMediaStreamSource(this.stream).connect(worklet)
      worklet.port.onmessage = (e: MessageEvent<{ pcm: ArrayBuffer }>) => {
        if (!this.muted && socket.readyState === WebSocket.OPEN) socket.send(e.data.pcm)
      }
    }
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
    this.socket?.close()
    this.stream?.getTracks().forEach((t) => t.stop())
    void this.capture?.close().catch(() => {})
    void this.play?.close().catch(() => {})
    this.socket = null; this.stream = null; this.capture = null; this.play = null
  }
}

/** A soft ring while a call rings: two tones, a second on and two off. */
function useRing(on: boolean) {
  useEffect(() => {
    if (!on) return
    const ctx = new AudioContext()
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

const clock = (ms: number) => { const s = Math.max(0, Math.floor(ms / 1000)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}` }

/** The calls, over every screen. */
export function CallLayer() {
  const [calls, setCalls] = useState<Call[]>([])
  const [ended, setEnded] = useState<Call | null>(null)
  const [, tick] = useState(0)
  const sounds = useRef(new Map<string, Sound>())
  useEffect(() => {
    void coreGet<Call[]>('/linked/calls').then(setCalls, () => {})
    const take = (c: Call) => {
      setCalls((all) => (c.state === 'ended' ? all.filter((x) => keyOf(x) !== keyOf(c)) : [...all.filter((x) => keyOf(x) !== keyOf(c)), c]))
      if (c.state === 'ended') {
        sounds.current.get(keyOf(c))?.stop()
        sounds.current.delete(keyOf(c))
        carried.delete(keyOf(c))
        setEnded(c)
        window.setTimeout(() => setEnded((e) => (e && keyOf(e) === keyOf(c) ? null : e)), 2500)
      } else if (carried.has(keyOf(c)) && !sounds.current.has(keyOf(c))) {
        const sound = new Sound()
        sounds.current.set(keyOf(c), sound)
        void sound.start(c)
      }
    }
    wanting.add(take)
    const off = onCoreEvent('linked.call', (e) => { if (typeof e.data.id === 'string' && typeof e.data.state === 'string') take(e.data as unknown as Call) })
    const timer = window.setInterval(() => tick((n) => n + 1), 1000)
    return () => { off(); wanting.delete(take); window.clearInterval(timer); sounds.current.forEach((s) => s.stop()) }
  }, [])
  const c = calls.find((x) => x.state !== 'ringing') ?? calls[0]
  useRing(!!c && c.state === 'ringing')
  if (!c) {
    return ended ? (
      <div className="call" role="status"><span className="call__who"><strong>{ended.name}</strong><span>{ended.why === 'missed' ? 'Missed call' : ended.connected_at ? `Call ended · ${clock(Date.now() - ended.connected_at)}` : ended.why === 'declined' ? 'Declined' : 'Call ended'}</span></span></div>
    ) : null
  }
  const here = carried.has(keyOf(c))
  const act = (what: 'answer' | 'decline' | 'hangup') => {
    if (what === 'answer') carried.add(keyOf(c))
    void coreSend('POST', `${base(c.account, c.id)}/${what}`).catch((e: Error) => { carried.delete(keyOf(c)); toast(`Not done. ${e.message}`, undefined, 'task-failed') })
  }
  const mute = () => {
    const sound = sounds.current.get(keyOf(c))
    if (sound) sound.muted = !c.muted
    void coreSend<Call>('PUT', `${base(c.account, c.id)}/mute`, { muted: !c.muted }).then((x) => setCalls((all) => all.map((y) => (keyOf(y) === keyOf(x) ? x : y))), () => {})
  }
  const said = c.state === 'ringing' ? `WhatsApp ${c.video ? 'video call (answered with voice)' : 'voice call'}` : c.state === 'calling' ? 'Calling…' : c.connected_at ? clock(Date.now() - c.connected_at) : 'Connecting…'
  return (
    <div className="call" role="dialog" aria-label={`Call with ${c.name}`} data-state={c.state}>
      <span className="call__who"><strong>{c.name}</strong><span>{said}{!here && c.state !== 'ringing' ? ' · in another window' : ''}</span></span>
      {c.state === 'ringing' ? (
        <span className="call__acts">
          <Button size="sm" variant="danger" onClick={() => act('decline')}><Icon icon={PhoneOff} size="sm" />Decline</Button>
          <Button size="sm" variant="primary" onClick={() => act('answer')}><Icon icon={Phone} size="sm" />Answer</Button>
        </span>
      ) : (
        <span className="call__acts">
          {c.state === 'connected' && <Button size="sm" variant="ghost" iconOnly pressed={c.muted} aria-label={c.muted ? 'Unmute' : 'Mute'} onClick={mute}><Icon icon={c.muted ? MicOff : Mic} size="sm" /></Button>}
          <Button size="sm" variant="danger" onClick={() => act('hangup')}><Icon icon={PhoneOff} size="sm" />{c.state === 'calling' ? 'Stop' : 'Hang up'}</Button>
        </span>
      )}
    </div>
  )
}
