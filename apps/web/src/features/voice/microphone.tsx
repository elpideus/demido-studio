/* The microphone: whether this window may use it, and a try that shows it hears. What it hears here goes nowhere. */
import { useEffect, useRef, useState } from 'react'
import { Mic, MicOff } from 'lucide-react'
import { openMicrophone } from '@/data/voice'
import { Button, SettingRow } from '@/ui'

type State = 'asks' | 'allowed' | 'blocked' | 'none' | 'closed'
const SAID: Record<State, string> = {
  asks: 'You are asked for it the first time.',
  allowed: 'Ready. It is only open while you talk or dictate.',
  blocked: 'It is blocked for Demido. Allow it in the settings of your browser or system.',
  none: 'There is none on this computer. Connect one, and it is found by itself.',
  closed: 'A browser gives it only to a secure address. Open Demido on this computer itself, or over https.',
}

/** How it stands, followed as microphones come and go and as it is allowed or blocked. `name`: which one it is, once allowed. */
function useMicrophone(): { state: State | null; name: string | null } {
  const [now, setNow] = useState<{ state: State | null; name: string | null }>({ state: null, name: null })
  useEffect(() => {
    const media = navigator.mediaDevices as MediaDevices | undefined
    if (!media?.getUserMedia) { setNow({ state: 'closed', name: null }); return }
    let alive = true, asked: PermissionStatus | null = null
    const look = async () => {
      // Not every browser says whether it is allowed: it is then asked for, as the first time.
      asked ??= await Promise.resolve(navigator.permissions?.query({ name: 'microphone' as PermissionName })).catch(() => null) ?? null
      const all = await media.enumerateDevices().catch(() => [])
      if (!alive) return
      if (asked) asked.onchange = () => void look()
      const mine = all.filter((d) => d.kind === 'audioinput')
      setNow({ state: asked?.state === 'denied' ? 'blocked' : !mine.length ? 'none' : asked?.state === 'granted' ? 'allowed' : 'asks', name: (mine.find((d) => d.deviceId === 'default') ?? mine[0])?.label.replace(/^Default - /, '') || null })
    }
    const again = () => void look()
    void look()
    media.addEventListener?.('devicechange', again)
    return () => { alive = false; media.removeEventListener?.('devicechange', again); if (asked) asked.onchange = null }
  }, [])
  return now
}

/** While it is tried: how loud it is, drawn straight onto the bar, since React would be too slow for it. */
function useTry() {
  const [on, setOn] = useState(false)
  const [heard, setHeard] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const bar = useRef<HTMLSpanElement>(null)
  useEffect(() => {
    if (!on) return
    let over = false, raf = 0, stream: MediaStream | null = null, sound: AudioContext | null = null
    setHeard(false); setProblem(null)
    void openMicrophone(() => over).then((s) => {
      if (!s) return
      stream = s
      sound = new AudioContext()
      const ear = sound.createAnalyser()
      ear.fftSize = 512
      sound.createMediaStreamSource(s).connect(ear)
      const wave = new Float32Array(ear.fftSize)
      let level = 0
      const frame = () => {
        ear.getFloatTimeDomainData(wave)
        const loud = Math.min(1, Math.sqrt(wave.reduce((n, v) => n + v * v, 0) / wave.length) * 6)
        level = Math.max(loud, level * 0.9)
        bar.current?.style.setProperty('--d-meter', `${Math.round(level * 100)}%`)
        if (loud > 0.15) setHeard(true)
        raf = requestAnimationFrame(frame)
      }
      frame()
    }).catch((e: Error) => { if (!over) { setProblem(e.message); setOn(false) } })
    return () => { over = true; cancelAnimationFrame(raf); stream?.getTracks().forEach((t) => t.stop()); void sound?.close() }
  }, [on])
  return { on, toggle: () => setOn(!on), heard, problem, bar }
}

export function Microphone() {
  const { state, name } = useMicrophone()
  const { on, toggle, heard, problem, bar } = useTry()
  const can = state === 'asks' || state === 'allowed'
  return (
    <SettingRow icon={state && !can ? MicOff : Mic} label="Microphone" desc={problem ? `It could not be opened. ${problem}` : on ? (heard ? 'It hears you.' : 'Say something.') : <>{state && SAID[state]}{name && can && <> It is {name}.</>}</>}>
      {on && <div className="d-meter voice-level" role="meter" aria-label="How loud you are" aria-valuemin={0} aria-valuemax={100} aria-valuetext={heard ? 'It hears you' : 'Nothing yet'}><span ref={bar} /></div>}
      {can && <Button size="sm" pressed={on} onClick={toggle}>{on ? 'Stop' : 'Try it'}</Button>}
    </SettingRow>
  )
}
