/* A voice message recorded here. */
import { useRef, useState } from 'react'
import { openMicrophone } from '@/data/voice'
import type { Pending } from './files'

const toB64 = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes))

/** A voice message recorded here: Opus, as WhatsApp's own; the core puts Chromium's WebM into Ogg. */
export function useRecorder() {
  const [recording, setRecording] = useState(false)
  const [seconds, setSeconds] = useState(0)
  const [levels, setLevels] = useState<number[]>([])
  const parts = useRef<{ recorder: MediaRecorder; stream: MediaStream; chunks: Blob[]; levels: number[]; timer: number; started: number; context: AudioContext } | null>(null)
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
      analyser.fftSize = 512
      context.createMediaStreamSource(stream).connect(analyser)
      const buffer = new Uint8Array(analyser.fftSize)
      const state = { recorder, stream, chunks: [] as Blob[], levels: [] as number[], timer: 0, started: Date.now(), context }
      recorder.ondataavailable = (e) => e.data.size && state.chunks.push(e.data)
      state.timer = window.setInterval(() => {
        analyser.getByteTimeDomainData(buffer)
        let sum = 0
        for (const v of buffer) sum += ((v - 128) / 128) ** 2
        state.levels.push(Math.min(100, Math.round(Math.sqrt(sum / buffer.length) * 300)))
        setLevels(state.levels.slice(-40))
        setSeconds(Math.floor((Date.now() - state.started) / 1000))
      }, 100)
      recorder.start(250)
      parts.current = state
    } catch (e) {
      stream.getTracks().forEach((t) => t.stop())
      throw e
    }
    setRecording(true); setSeconds(0); setLevels([])
    return true
  }
  /** Ends it, the microphone at once; `keep`: gives what was recorded. */
  const stop = (keep: boolean) => new Promise<Pending | null>((resolve) => {
    run.current++
    const p = parts.current
    if (!p) { resolve(null); return }
    parts.current = null
    window.clearInterval(p.timer)
    const seconds = Math.max(1, Math.round((Date.now() - p.started) / 1000))
    p.recorder.onstop = () => {
      p.stream.getTracks().forEach((t) => t.stop())
      void p.context.close()
      if (!keep || !p.chunks.length) { resolve(null); return }
      const type = p.recorder.mimeType || 'audio/webm'
      const blob = new Blob(p.chunks, { type })
      // WhatsApp's waveform: 64 values from 0 to 100.
      const wave = new Uint8Array(64)
      for (let i = 0; i < 64; i++) wave[i] = p.levels[Math.floor((i * p.levels.length) / 64)] ?? 0
      const ext = type.includes('ogg') ? 'ogg' : type.includes('mp4') ? 'm4a' : 'webm'
      resolve({ file: new File([blob], `voice.${ext}`, { type }), kind: 'voice', seconds, waveform: toB64(wave) })
    }
    p.recorder.stop()
    setRecording(false)
  })
  return { recording, seconds, levels, start, stop }
}
export type Recorder = ReturnType<typeof useRecorder>
