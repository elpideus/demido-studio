/* The microphone: whether this window may use it, which one, and a try that shows it hears. What it hears here goes nowhere. And
   the loudspeaker Demido speaks through (DECISIONS V20). */
import { useEffect, useRef, useState } from 'react'
import { Mic, MicOff, Volume2 } from 'lucide-react'
import { chooseDevice, choosesSpeaker, openMicrophone, throughSpeaker, useDevices, type Device } from '@/data/voice'
import { Button, Select, SettingRow } from '@/ui'

type State = 'asks' | 'allowed' | 'blocked' | 'none' | 'closed'
const SAID: Record<State, string> = {
  asks: 'You are asked for it the first time.',
  allowed: 'Ready. It is only open while you talk or dictate.',
  blocked: 'It is blocked for Demido. Allow it in the settings of your browser or system.',
  none: 'There is none on this computer. Connect one, and it is found by itself.',
  closed: 'A browser gives it only to a secure address. Open Demido on this computer itself, or over https.',
}

/** The devices of one kind that can be told apart. A browser gives their names only once the microphone is allowed; the entries it
    makes for the system's own choice are not devices. */
const those = (all: MediaDeviceInfo[], kind: MediaDeviceKind): Device[] => all.filter((d) => d.kind === kind && d.label && !['', 'default', 'communications'].includes(d.deviceId)).map((d) => ({ id: d.deviceId, label: d.label }))
interface Now { state: State | null; name: string | null; microphones: Device[]; speakers: Device[] }
const UNKNOWN: Now = { state: null, name: null, microphones: [], speakers: [] }

/** How it stands, followed as devices come and go and as it is allowed or blocked. `name`: which one the system uses, once
    allowed. */
export function useSound(): Now {
  const [now, setNow] = useState(UNKNOWN)
  useEffect(() => {
    const media = navigator.mediaDevices as MediaDevices | undefined
    if (!media?.getUserMedia) { setNow({ ...UNKNOWN, state: 'closed' }); return }
    let alive = true, asked: PermissionStatus | null = null
    const look = async () => {
      // Not every browser says whether it is allowed: it is then asked for, as the first time.
      asked ??= await Promise.resolve(navigator.permissions?.query({ name: 'microphone' as PermissionName })).catch(() => null) ?? null
      const all = await media.enumerateDevices().catch(() => [])
      if (!alive) return
      if (asked) asked.onchange = () => void look()
      const mine = all.filter((d) => d.kind === 'audioinput')
      setNow({ state: asked?.state === 'denied' ? 'blocked' : !mine.length ? 'none' : asked?.state === 'granted' ? 'allowed' : 'asks', name: (mine.find((d) => d.deviceId === 'default') ?? mine[0])?.label.replace(/^Default - /, '') || null, microphones: those(all, 'audioinput'), speakers: those(all, 'audiooutput') })
    }
    const again = () => void look()
    void look()
    media.addEventListener?.('devicechange', again)
    return () => { alive = false; media.removeEventListener?.('devicechange', again); if (asked) asked.onchange = null }
  }, [])
  return now
}

/** One of the devices, or the system's own. One chosen before that is not connected now is still named. */
function Which({ which, all, label, usual }: { which: 'microphone' | 'speaker'; all: Device[]; label: string; usual: string }) {
  const chosen = useDevices((s) => s[which])
  const away = chosen && !all.some((d) => d.id === chosen.id)
  return <Select label={label} value={chosen?.id ?? ''} onChange={(id) => chooseDevice(which, all.find((d) => d.id === id) ?? null)}
    options={[{ value: '', label: usual }, ...all.map((d) => ({ value: d.id, label: d.label })), ...(away ? [{ value: chosen.id, label: `${chosen.label}, not connected` }] : [])]} />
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

export function Microphone({ sound }: { sound: Now }) {
  const { state, name, microphones } = sound
  const chosen = useDevices((s) => s.microphone)
  const away = chosen && microphones.length > 0 && !microphones.some((d) => d.id === chosen.id)
  const { on, toggle, heard, problem, bar } = useTry()
  const can = state === 'asks' || state === 'allowed'
  return (
    <SettingRow icon={state && !can ? MicOff : Mic} label="Microphone" desc={problem ? `It could not be opened. ${problem}` : on ? (heard ? 'It hears you.' : 'Say something.') : <>{state && SAID[state]}{can && (away ? <> The one you chose is not connected, so the system’s is used.</> : name && !chosen && <> It is {name}.</>)}</>}>
      {on && <div className="d-meter voice-level" role="meter" aria-label="How loud you are" aria-valuemin={0} aria-valuemax={100} aria-valuetext={heard ? 'It hears you' : 'Nothing yet'}><span ref={bar} /></div>}
      {can && !on && (microphones.length > 1 || chosen) && <Which which="microphone" all={microphones} label="Which microphone" usual="The system’s" />}
      {can && <Button size="sm" pressed={on} onClick={toggle}>{on ? 'Stop' : 'Try it'}</Button>}
    </SettingRow>
  )
}

/** Two short notes through the loudspeaker that is chosen. */
async function chime() {
  const sound = new AudioContext()
  await throughSpeaker(sound)
  const end = sound.currentTime + 0.7
  for (const [note, at] of [[523.25, 0], [659.25, 0.18]] as const) {
    const tone = sound.createOscillator(), loud = sound.createGain(), from = sound.currentTime + at
    tone.frequency.value = note
    loud.gain.setValueAtTime(0, from)
    loud.gain.linearRampToValueAtTime(0.2, from + 0.02)
    loud.gain.exponentialRampToValueAtTime(0.001, end)
    tone.connect(loud).connect(sound.destination)
    tone.start(from); tone.stop(end)
  }
  setTimeout(() => void sound.close(), 1000)
}

export function Loudspeaker({ sound: { speakers } }: { sound: Now }) {
  const chosen = useDevices((s) => s.speaker)
  const away = chosen && speakers.length > 0 && !speakers.some((d) => d.id === chosen.id)
  const can = choosesSpeaker()
  return (
    <SettingRow icon={Volume2} label="Loudspeaker" desc={!can ? 'The one your system uses. This browser lets no page choose another.' : away ? 'The one you chose is not connected, so the system’s is used.' : speakers.length || chosen ? 'What Demido speaks through.' : 'The one your system uses. Others are listed once the microphone is allowed.'}>
      {can && (speakers.length > 1 || chosen) && <Which which="speaker" all={speakers} label="Which loudspeaker" usual="The system’s" />}
      <Button size="sm" onClick={() => void chime()}>Play a sound</Button>
    </SettingRow>
  )
}
