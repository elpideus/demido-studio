/* A voice message recorded here. */
import { useRef, useState } from 'react'
import { toast } from '@/data/toasts'
import { openMicrophone } from '@/data/voice'
import type { Pending } from './files'

const toB64 = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes))
/** WhatsApp's waveform: 64 values from 0 to 100. */
const waveOf = (levels: number[]) => toB64(Uint8Array.from({ length: 64 }, (_, i) => levels[Math.floor((i * levels.length) / 64)] ?? 0))

/** A voice message recorded here: Opus, as WhatsApp's own; the core puts Chromium's WebM into Ogg. */
export function useRecorder() {
  const [recording, setRecording] = useState(false)
  const [seconds, setSeconds] = useState(0)
  const [levels, setLevels] = useState<number[]>([])
  /** The microphone went away in the middle: what was recorded until then waits, to be sent or thrown away. */
  const [cut, setCut] = useState(false)
  /** It waits, and what was recorded until then can be listened to as soon as the recorder gave it. */
  const [held, setHeld] = useState(false)
  const [heard, setHeard] = useState<{ src: string; waveform: string } | null>(null)
  const forget = () => { setHeld(false); setHeard((was) => { if (was) URL.revokeObjectURL(was.src); return null }) }
  const parts = useRef<{ recorder: MediaRecorder; stream: MediaStream; chunks: Blob[]; levels: number[]; timer: number; started: number; context: AudioContext; /** The recorder has given all it had, at this time. */ ended: Promise<number>; /** How long it waited in all, and since when it waits now. */ waited: number; since: number | null } | null>(null)
  /** Counts the starts and the stops: a start the browser is still asking about is over once this has moved on. */
  const run = useRef(0)
  const start = async () => {
    const mine = ++run.current
    const stream = await openMicrophone(() => run.current !== mine)
    if (!stream) return false
    try {
      const type = ['audio/ogg;codecs=opus', 'audio/webm;codecs=opus', 'audio/mp4'].find((t) => MediaRecorder.isTypeSupported(t))
      const recorder = new MediaRecorder(stream, type ? { mimeType: type, audioBitsPerSecond: 32000 } : undefined)
      const context = new AudioContext()
      const analyser = context.createAnalyser()
      // As long as from one look to the next: a short sound is not missed between two.
      analyser.fftSize = 4096
      context.createMediaStreamSource(stream).connect(analyser)
      const buffer = new Uint8Array(analyser.fftSize)
      // Heard once, whoever ends it: the person, or the browser when the microphone goes away.
      const ended = new Promise<number>((done) => { recorder.onstop = () => done(Date.now()) })
      const state = { recorder, stream, chunks: [] as Blob[], levels: [] as number[], timer: 0, started: Date.now(), context, ended, waited: 0, since: null as number | null }
      recorder.ondataavailable = (e) => e.data.size && state.chunks.push(e.data)
      state.timer = window.setInterval(() => {
        if (state.since !== null) return
        analyser.getByteTimeDomainData(buffer)
        let sum = 0
        for (const v of buffer) sum += ((v - 128) / 128) ** 2
        state.levels.push(Math.min(100, Math.round(Math.sqrt(sum / buffer.length) * 300)))
        setLevels(state.levels.slice(-40))
        setSeconds(Math.floor((Date.now() - state.started - state.waited) / 1000))
      }, 100)
      recorder.start(250)
      parts.current = state
      void ended.then(() => {
        if (parts.current !== state) return
        window.clearInterval(state.timer)
        if (state.chunks.length) { setCut(true); return }
        void stop(false)
        toast('The microphone went away before anything was recorded.', undefined, 'task-failed')
      })
    } catch (e) {
      stream.getTracks().forEach((t) => t.stop())
      throw e
    }
    setRecording(true); setSeconds(0); setLevels([]); setCut(false); forget()
    return true
  }
  /** Waits, with the microphone hearing nothing, and gives what there is to be listened to. */
  const hold = async () => {
    const p = parts.current
    if (!p || p.recorder.state !== 'recording') return
    p.since = Date.now()
    setHeld(true)
    const rest = new Promise((done) => p.recorder.addEventListener('dataavailable', done, { once: true }))
    p.recorder.pause()
    p.recorder.requestData()
    for (const t of p.stream.getTracks()) t.enabled = false
    await rest
    if (parts.current === p && p.since !== null) setHeard({ src: URL.createObjectURL(new Blob(p.chunks, { type: p.recorder.mimeType || 'audio/webm' })), waveform: waveOf(p.levels) })
  }
  /** Goes on where it waited. */
  const goOn = () => {
    const p = parts.current
    if (!p || p.since === null || p.recorder.state !== 'paused') return
    for (const t of p.stream.getTracks()) t.enabled = true
    p.recorder.resume()
    p.waited += Date.now() - p.since
    p.since = null
    forget()
  }
  /** Ends it, the microphone at once; `keep`: gives what was recorded. */
  const stop = async (keep: boolean): Promise<Pending | null> => {
    run.current++
    const p = parts.current
    if (!p) return null
    parts.current = null
    window.clearInterval(p.timer)
    setRecording(false); forget()
    if (p.recorder.state !== 'inactive') p.recorder.stop()
    const over = await p.ended, seconds = Math.max(1, Math.round(((p.since ?? over) - p.started - p.waited) / 1000))
    p.stream.getTracks().forEach((t) => t.stop())
    void p.context.close()
    if (!keep || !p.chunks.length) return null
    const type = p.recorder.mimeType || 'audio/webm'
    const blob = new Blob(p.chunks, { type })
    const ext = type.includes('ogg') ? 'ogg' : type.includes('mp4') ? 'm4a' : 'webm'
    return { file: new File([blob], `voice.${ext}`, { type }), kind: 'voice', seconds, waveform: waveOf(p.levels) }
  }
  return { recording, seconds, levels, cut, held, heard, start, hold, goOn, stop }
}
export type Recorder = ReturnType<typeof useRecorder>
