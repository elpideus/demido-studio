/* Demido's voices: their names, the recordings they are made from, and each heard before it is chosen. In Voice, the talk and a
   character's page. */
import { useEffect, useRef, useState } from 'react'
import { onCoreEvent } from '@/data/core'
import { toast } from '@/data/toasts'
import { ReadAloud, throughSpeaker, voiceStatus, type VoiceStatus } from '@/data/voice'

type Voices = VoiceStatus['voices']
/** The core's voices, each with whether it is on this computer. Empty until they are read. */
export function useVoices(): Voices {
  const [voices, setVoices] = useState<Voices>([])
  useEffect(() => {
    const read = () => void voiceStatus().then((s) => setVoices(s.voices), () => {})
    read()
    const offs = ['voice.downloaded', 'voice.removed'].map((kind) => onCoreEvent(kind, read))
    return () => offs.forEach((off) => off())
  }, [])
  return voices
}
/** The voice used until another is chosen. */
export const FIRST = '2181'
/** A voice by the name it has in every list. Their speakers gave no names, so they are counted. */
export const voiceName = (voices: Voices, id: string) => { const at = voices.findIndex((v) => v.id === id); return at < 0 ? 'A voice' : `Voice ${at + 1}` }

/** What a voice says to be heard, when nothing else is asked of it, and the most it can be asked. */
export const SAMPLE = 'Hello. This is how I sound when I read to you, or when we talk.'
export const LONGEST_SAMPLE = 300

/** Who is heard now, and how: the voice itself, which takes a moment to begin, or the recording it is made from. */
export interface Heard { id: string; how: 'starting' | 'saying' | 'recording' }
/** Lets a voice say a sentence (`say`), or plays its recording (`play`). Pressed again it stops, as it does when the page is
    left; another takes its place. */
export function useHear() {
  const [heard, setHeard] = useState<Heard | null>(null)
  const now = useRef<{ stop: () => void } | null>(null)
  useEffect(() => () => { now.current?.stop(); now.current = null }, [])
  const stop = () => { now.current?.stop(); now.current = null; setHeard(null) }
  const failed = (mine: { stop: () => void }, why: string) => {
    // Stopped before it began: nobody needs to be told.
    if (now.current !== mine) return
    now.current = null
    setHeard(null)
    toast(why, undefined, 'task-failed')
  }
  const play = (id: string) => {
    const again = heard?.id === id && heard.how === 'recording'
    stop()
    if (again) return
    const it = new Audio(`/api/v1/voice/voices/${encodeURIComponent(id)}`)
    const mine = { stop: () => it.pause() }
    now.current = mine
    setHeard({ id, how: 'recording' })
    it.onended = () => { if (now.current === mine) stop() }
    void throughSpeaker(it).then(() => { if (now.current === mine) return it.play() }).catch((e: Error) => failed(mine, `The recording could not be played. ${e.message}`))
  }
  const say = (id: string, words = SAMPLE) => {
    const again = heard?.id === id && heard.how !== 'recording'
    stop()
    if (again) return
    const it: ReadAloud = new ReadAloud({ say: words.trim().slice(0, LONGEST_SAMPLE) || SAMPLE }, id, (state, why) => {
      if (state === 'failed') failed(mine, `The voice could not be heard. ${why ?? ''}`.trim())
      else if (now.current !== mine) return
      else if (state === 'done') { now.current = null; setHeard(null) }
      else setHeard({ id, how: state === 'speaking' ? 'saying' : 'starting' })
    })
    const mine = { stop: () => it.stop() }
    now.current = mine
    it.start()
  }
  return { heard, play, say }
}
