/* Demido's voices: their names, and the recordings they are made from. In Voice, the talk and a character's page. */
import { useEffect, useRef, useState } from 'react'
import { onCoreEvent } from '@/data/core'
import { toast } from '@/data/toasts'
import { voiceStatus, type VoiceStatus } from '@/data/voice'

type Voices = VoiceStatus['voices']
/** The core's voices, each with whether it is on this computer. Empty until they are read. */
export function useVoices(): Voices {
  const [voices, setVoices] = useState<Voices>([])
  useEffect(() => {
    const read = () => void voiceStatus().then((s) => setVoices(s.voices), () => {})
    read()
    return onCoreEvent('voice.downloaded', read)
  }, [])
  return voices
}
/** The voice used until another is chosen. */
export const FIRST = '2181'
/** A voice by the name it has in every list. Their speakers gave no names, so they are counted. */
export const voiceName = (voices: Voices, id: string) => { const at = voices.findIndex((v) => v.id === id); return at < 0 ? 'A voice' : `Voice ${at + 1}` }

/** Plays a voice's recording. `playing`: whose is heard now. Pressed again it stops, as it does when the page is left; another
    takes its place. */
export function useHear() {
  const [playing, setPlaying] = useState<string | null>(null)
  const sound = useRef<HTMLAudioElement | null>(null)
  const stop = () => { sound.current?.pause(); sound.current = null; setPlaying(null) }
  useEffect(() => () => { sound.current?.pause(); sound.current = null }, [])
  const hear = (id: string) => {
    const again = playing === id
    stop()
    if (again) return
    const it = new Audio(`/api/v1/voice/voices/${encodeURIComponent(id)}`)
    sound.current = it
    setPlaying(id)
    it.onended = () => { if (sound.current === it) stop() }
    it.play().catch((e: Error) => {
      // Stopped before it began: nobody needs to be told.
      if (sound.current !== it) return
      stop()
      toast(`The recording could not be played. ${e.message}`, undefined, 'task-failed')
    })
  }
  return { playing, hear }
}
