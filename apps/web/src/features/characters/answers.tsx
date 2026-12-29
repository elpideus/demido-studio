/* How a character answers: its model, whether that thinks first, its voice and its temperature. On its page each is kept as it is
   changed; for a new one they are kept with the rest. */
import { useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { AudioLines, Brain, Box, Play, Square, Thermometer } from 'lucide-react'
import { changeCharacter, readCharacters, type Character, type NewCharacter } from '@/data/characters'
import { useLocal } from '@/data/local-models'
import { useModelChoices } from '@/data/model-choices'
import { useCalled } from '@/data/model-names'
import { useChosenModels } from '@/data/providers'
import { toast } from '@/data/toasts'
import { goesTo } from '@/features/sessions/controls'
import { useHear, useVoices, voiceName } from '@/features/voice/voices'
import { useGone } from '@/features/voice/where'
import { Button, Icon, Select, SettingRow, Slider, Switch, Tip } from '@/ui'

/** What of a character is written by hand: all but its id, its picture and its dates. */
export const partsOf = (c: NewCharacter): NewCharacter => ({ name: c.name, about: c.about, model: c.model, thinking: c.thinking, temperature: c.temperature, instructions: c.instructions, voice: c.voice, greeting: c.greeting, starters: c.starters, tools: c.tools })

const LEVELS: Record<string, string> = { on: 'On', minimal: 'Very little', low: 'A little', medium: 'Some', high: 'A lot', xhigh: 'Very long', max: 'As long as it can' }
/** The ways a model can think. Not known of every model, and never of the one a new session will have. */
function useLevels(model: string | null): string[] | undefined {
  const here = useLocal((s) => s.list?.models.find((m) => m.id === model)?.thinking)
  const elsewhere = useChosenModels().find((m) => m.id === model)?.thinking
  return here ?? elsewhere
}

export function HowItAnswers({ value: c, onChange }: { value: NewCharacter; onChange: (part: Partial<NewCharacter>) => void }) {
  const navigate = useNavigate()
  const choices = useModelChoices()
  const called = useCalled()
  const gone = useGone(c.model)
  const levels = useLevels(c.model)
  const voices = useVoices()
  const { heard, say } = useHear()
  const voice = voices.find((v) => v.id === c.voice)
  const can = levels ?? ['on'], cannot = Boolean(c.thinking && c.thinking !== 'off' && !can.includes(c.thinking))
  const thinks = cannot ? [...can, c.thinking!] : can
  return (
    <div className="d-settings">
      <SettingRow wide icon={Box} label="Model" desc={gone ? 'It is not here any more. Choose another.' : c.model ? `${goesTo(c.model)}.` : 'The one any new session begins with.'}>
        <Select label="Its model" value={c.model ?? ''} onChange={(v) => onChange({ model: v || null })}
          options={[{ value: '', label: 'As a new session' }, ...choices, ...(c.model && !choices.some((o) => o.value === c.model) ? [{ value: c.model, label: gone ? `${called(c.model)}, not here now` : called(c.model) }] : [])]} />
      </SettingRow>
      <SettingRow wide icon={Brain} label="Thinking" desc={levels && cannot ? 'Its model does not think this way, so it answers as the model does.' : 'Whether it thinks before it answers. It takes longer, and is right more often.'}>
        <Select label="Whether it thinks first" value={c.thinking ?? ''} onChange={(v) => onChange({ thinking: v || null })} options={[{ value: '', label: 'As its model does' }, { value: 'off', label: 'Off' }, ...thinks.map((l) => ({ value: l, label: LEVELS[l] ?? l }))]} />
      </SettingRow>
      <SettingRow wide icon={AudioLines} label="Voice" desc={voice && !voice.present ? <>Not on this computer yet. <button type="button" className="chr-link" onClick={() => navigate('/voice')}>Get it in Voice</button></> : 'What it speaks in, and what its answers are read aloud in.'}>
        <Select label="Its voice" value={c.voice ?? ''} onChange={(v) => onChange({ voice: v || null })} options={[{ value: '', label: 'The one chosen in Voice' }, ...voices.map((v) => ({ value: v.id, label: voiceName(voices, v.id) })), ...(c.voice && !voice ? [{ value: c.voice, label: voiceName(voices, c.voice) }] : [])]} />
        {voice?.present && <Tip label={heard ? 'Stop' : 'Hear it'}><Button variant="ghost" iconOnly aria-label={heard ? 'Stop the voice' : 'Hear it'} pressed={Boolean(heard)} onClick={() => say(voice.id, c.greeting || undefined)}><Icon icon={heard ? Square : Play} /></Button></Tip>}
      </SettingRow>
      <SettingRow wide icon={Thermometer} label="Temperature" desc={c.temperature === null ? 'As its model is set. Turn it on to choose.' : 'Low is steady and plain, high is varied and may wander.'}>
        {c.temperature !== null && <Slider label="Temperature" min={0} max={2} step={0.05} value={c.temperature} onChange={(v) => onChange({ temperature: v })} format={(v) => v.toFixed(2)} />}
        <Switch label="A temperature of its own" checked={c.temperature !== null} onChange={(on) => onChange({ temperature: on ? 0.7 : null })} />
      </SettingRow>
    </div>
  )
}

const REST_MS = 350
/** One that is there, changed where it is shown: each change is kept when the hand rests, also when the page is left before
    that. */
export function useKeeping(character: Character): { value: NewCharacter; change: (part: Partial<NewCharacter>) => void } {
  const [draft, setDraft] = useState<NewCharacter | null>(null)
  const waiting = useRef<{ timer: ReturnType<typeof setTimeout>; send: () => void } | null>(null)
  useEffect(() => () => { if (waiting.current) { clearTimeout(waiting.current.timer); waiting.current.send() } }, [])
  const change = (part: Partial<NewCharacter>) => {
    const next = { ...partsOf(draft ?? character), ...part }
    setDraft(next)
    if (waiting.current) clearTimeout(waiting.current.timer)
    const send = () => {
      waiting.current = null
      changeCharacter(character.id, next).then(readCharacters, (e: Error) => { toast(`${character.name} is not changed. ${e.message}`, undefined, 'task-failed') })
        // A change made since is on its way itself.
        .finally(() => setDraft((now) => (now === next ? null : now)))
    }
    waiting.current = { timer: setTimeout(send, REST_MS), send }
  }
  return { value: draft ?? character, change }
}
