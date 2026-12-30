/* Voice (DECISIONS V7): talking with Demido, what that needs, how it sounds, and dictation. The talk itself is a screen of its
   own that takes the whole window: `/voice/talk` (live.tsx). */
import { useCallback, useEffect, useId, useState } from 'react'
import { Route, Routes, useNavigate } from 'react-router'
import { AudioLines, Box, Download, Ear, Globe, Hand, Headphones, Hourglass, House, Languages, MessageCircle, PenLine, Play, Square, Trash2, UsersRound, type LucideIcon } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { onCoreEvent } from '@/data/core'
import { useDraft } from '@/data/drafts'
import { useModelChoices } from '@/data/model-choices'
import { useCalled } from '@/data/model-names'
import { costsMoney } from '@/data/providers'
import { setSetting, useSetting } from '@/data/settings'
import { downloadVoice, removeVoice, stopDownload, voiceStatus, type VoicePart, type VoiceStatus } from '@/data/voice'
import { toast } from '@/data/toasts'
import { elsewhere } from '@/features/sessions/controls'
import { Inside, Part } from '@/features/tools/part'
import { Button, Dialog, Icon, Select, SettingRow, Signal, Skeleton, Switch } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { shortSize } from '@/ui/format'
import { Fact, FactList, Fold } from '@/ui/list'
import { Main, Screen } from '@/ui/screen'
import { VoiceMode } from './live'
import { Loudspeaker, Microphone, useSound } from './microphone'
import { FIRST, LONGEST_SAMPLE, SAMPLE, useHear, voiceName } from './voices'
import { useAnswers, useGone, useWeb, wordsGo } from './where'
import './voice.css'

export function VoicePage() {
  return (
    <Routes>
      <Route path="talk" element={<VoiceMode />} />
      <Route path="*" element={<VoiceHome />} />
    </Routes>
  )
}

/** What of voice is on this computer, and what is on its way. */
function useStatus() {
  const [status, setStatus] = useState<VoiceStatus | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [failed, setFailed] = useState<string | null>(null)
  const read = useCallback(() => voiceStatus().then((s) => { setStatus(s); setError(null) }, (e: Error) => setError(e.message)), [])
  useEffect(() => { void read() }, [read])
  const loading = Boolean(status?.downloading)
  useEffect(() => {
    if (!loading) return
    const t = setInterval(() => void read(), 1000)
    return () => clearInterval(t)
  }, [loading, read])
  useEffect(() => {
    const offs = [...['voice.downloaded', 'voice.download_stopped', 'voice.removed'].map((kind) => onCoreEvent(kind, () => void read())), onCoreEvent('voice.download_failed', (e) => { void read(); setFailed(String(e.data.problem)) })]
    return () => offs.forEach((off) => off())
  }, [read])
  const download = (second: boolean) => { setFailed(null); downloadVoice(second).then(setStatus, (e: Error) => setFailed(e.message)) }
  const stop = () => { stopDownload().then(setStatus, (e: Error) => toast(`The download could not be stopped. ${e.message}`, undefined, 'task-failed')) }
  const remove = (part: VoicePart['id'] | 'all') => { setFailed(null); removeVoice(part).then(setStatus, (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed')) }
  return { status, error, failed, read, download, stop, remove }
}

function VoiceHome() {
  const navigate = useNavigate()
  const { status, error, failed, read, download, stop, remove } = useStatus()
  const [removing, setRemoving] = useState<VoicePart['id'] | 'all' | null>(null)
  return (
    <Screen name="voice" list={false} details={status && <VoiceDetails status={status} onRemove={() => setRemoving('all')} />}>
      <Main app={{ icon: AudioLines, title: 'Voice' }}>
        <Inside>
          {!status ? error ? <Signal level="caution" actions={<Button size="sm" onClick={() => void read()}>Try again</Button>}>What is here for voice could not be read. {error}</Signal> : <Skeleton rows={6} lead />
            : <>
              <Start status={status} failed={failed} download={download} stop={stop} talk={() => navigate('/voice/talk')} />
              <div className="app-cols">
                <div><Needs /><Files status={status} download={download} onRemove={setRemoving} /></div>
                <div><Voices status={status} /><WhileYouTalk /><Dictated /></div>
              </div>
            </>}
        </Inside>
      </Main>
      {removing && status && (
        <Dialog open onOpenChange={(o) => !o && setRemoving(null)} title={removing === 'all' ? 'Remove all of voice’s files?' : `Remove ${PARTS[removing].name.toLowerCase()}?`}
          text={`${shortSize(status.parts.reduce((n, p) => n + (removing === 'all' || p.id === removing ? p.here : 0), 0))} is freed.${removing === 'whisper' ? ' Voice goes on without it.' : ' Talking, dictating and reading aloud need it: they work again once it is downloaded.'} What you said and heard is in your sessions, and stays.`}
          actions={<><Button onClick={() => setRemoving(null)}>Keep it</Button><Button variant="danger" onClick={() => { remove(removing); setRemoving(null) }}>Remove</Button></>} />
      )}
    </Screen>
  )
}

/** How it stands at a glance, the one thing to do now, and who hears what is said. */
function Start({ status, failed, download, stop, talk }: { status: VoiceStatus; failed: string | null; download: (second: boolean) => void; stop: () => void; talk: () => void }) {
  const navigate = useNavigate()
  const answers = useAnswers()
  const web = useWeb()
  const d = status.downloading
  const gone = useGone(useSetting<string>('voice.model', ''))
  const words = answers && !answers.none && !gone ? wordsGo(answers.model, web) : null
  // Some of it is here from before: it goes on from there.
  const begun = status.parts.some((p) => p.needed && p.state === 'partly')
  const [title, text] = d ? ['Getting ready', d.stopping ? 'Stopping…' : `${shortSize(d.done)} of ${shortSize(d.total)}${STAGES[d.stage] ? ` · ${STAGES[d.stage]}` : ''}`]
    : begun ? ['Talk with Demido, hands free', `${shortSize(status.missing_bytes)} is still to come. The download goes on where it stopped.`]
    : !status.ready ? ['Talk with Demido, hands free', `Its parts for hearing and speaking come first: ${shortSize(status.missing_bytes)}.`]
    : answers?.none ? ['There is no model to answer you', 'Get one for this computer, or choose one at a provider.']
    : gone ? ['The model you chose is not here any more', 'Choose another below, or let Demido take one that is here.']
    : ['Ready to talk', 'Speak as you would to a person. It answers aloud.']
  return (
    <section className="d-card voice-start" aria-label="Talk with Demido">
      <div className="voice-start__top">
        <span className="voice-start__art" data-ready={status.ready && !answers?.none && !gone ? '' : undefined}><Icon icon={AudioLines} size="xl" /></span>
        <div className="voice-start__said"><p className="voice-start__title">{title}</p><p className="voice-start__text" role={d ? 'status' : undefined}>{text}</p></div>
        {d ? <Button disabled={d.stopping} onClick={stop}><Icon icon={Square} size="sm" />{d.stopping ? 'Stopping…' : 'Stop'}</Button>
          : status.problem ? null
          : !status.ready ? <Button variant="primary" onClick={() => download(false)}><Icon icon={Download} />{begun ? 'Go on downloading' : 'Download'}</Button>
          : answers?.none ? <Button variant="primary" onClick={() => navigate('/models')}><Icon icon={Box} />Get a model</Button>
          : gone ? <Button variant="primary" onClick={() => setSetting('voice.model', undefined)}>Let Demido choose</Button>
          : <Button variant="primary" onClick={talk}><Icon icon={AudioLines} />Talk</Button>}
      </div>
      {d && d.total > 0 && <div className="d-meter" role="progressbar" aria-valuenow={Math.round((d.done / d.total) * 100)} aria-valuemin={0} aria-valuemax={100} aria-label="Downloaded"><span style={{ '--d-meter': `${(d.done / d.total) * 100}%` } as React.CSSProperties} /></div>}
      {status.problem && <Signal level="caution">{status.problem}</Signal>}
      {failed && !d && <Signal level="caution" actions={<Button size="sm" onClick={() => download(status.ready)}>Try again</Button>}>The download did not finish. {failed} What has come is kept.</Signal>}
      <p className="voice-start__goes" data-out={words?.out ? '' : undefined}><Icon icon={words?.out ? Globe : House} size="sm" /><span>What you say becomes text on this computer, and Demido’s voice is made here. {words?.text}</span></p>
    </section>
  )
}

/** What a talk is made of besides its files. */
function Needs() {
  const chosen = useSetting<string>('voice.model', '')
  const choices = useModelChoices()
  const called = useCalled()
  const gone = useGone(chosen)
  const answers = useAnswers()
  const sound = useSound()
  const model = gone ? 'It is not here any more. Choose another.'
    : chosen ? `For a new talk. One you go on with keeps its own.${costsMoney(chosen) ? ` ${elsewhere(chosen)} charges for each answer.` : ''}`
    : answers?.model ? `Now ${called(answers.model)}. A small model answers sooner, a large one is right more often.` : 'A small model answers sooner, a large one is right more often.'
  return (
    <Part title="What it needs">
      <div className="d-settings">
        <Microphone sound={sound} />
        <Loudspeaker sound={sound} />
        <SettingRow wide icon={Box} label="A model that answers" desc={model}>
          <Select label="The model that answers" value={chosen} onChange={(v) => setSetting('voice.model', v)}
            options={[{ value: '', label: answers?.ask && !chosen ? `As new sessions: ${called(answers.ask)}` : 'One on this computer' }, ...choices, ...(chosen && !choices.some((c) => c.value === chosen) ? [{ value: chosen, label: gone ? `${called(chosen)}, not here now` : called(chosen) }] : [])]} />
        </SettingRow>
      </div>
    </Part>
  )
}

const PARTS: Record<VoicePart['id'], { icon: LucideIcon; name: string; does: string; details?: string }> = {
  hearing: { icon: Ear, name: 'Hearing', does: 'Turns what you say into text, and knows when you have finished.' },
  speaking: { icon: MessageCircle, name: 'Speaking', does: 'Makes the voice.' },
  voices: { icon: UsersRound, name: 'Voices', does: 'The recordings each voice is made from.' },
  whisper: { icon: Headphones, name: 'A second listener', does: 'Not needed. It listens again where the first heard speech and no words, and takes a second longer.', details: 'The first listener is Parakeet. Now and then it misses what was said; Whisper turbo is then asked too.' },
}
const STAGES: Record<string, string> = { checking: 'Being checked', unpacking: 'Being unpacked', trying_again: 'The line broke. Trying again' }
/** How one part stands, in words. */
function standsAt(p: VoicePart): string {
  const some = `${shortSize(p.here)} of ${shortSize(p.bytes)}`
  switch (p.state) {
    case 'here': return `On this computer: ${shortSize(p.bytes)}.`
    case 'missing': return `Not on this computer: ${shortSize(p.bytes)}.`
    case 'partly': return `${some} is here. A download goes on from there.`
    case 'waiting': return 'It is next.'
    default: return `${some}${STAGES[p.state] ? `. ${STAGES[p.state]}…` : ', on its way.'}`
  }
}
/** Its files, part by part: how each stands, and getting or removing it. */
function Files({ status, download, onRemove }: { status: VoiceStatus; download: (second: boolean) => void; onRemove: (part: VoicePart['id']) => void }) {
  const busy = Boolean(status.downloading)
  return (
    <Part title="Its files" note="From their makers, each checked before it is used. A download that breaks off goes on where it stopped.">
      <div className="d-settings">
        {status.parts.map((p) => {
          const { icon, name, does, details } = PARTS[p.id]
          return (
            <SettingRow key={p.id} icon={icon} label={name} details={details} desc={<>{does} <span className="voice-part">{standsAt(p)}</span>{p.problem && !busy && <> {p.problem}</>}</>}>
              {/* Those it cannot do without come together, by the one button above. */}
              {!busy && !p.needed && status.ready && p.state !== 'here' && <Button size="sm" onClick={() => download(true)}><Icon icon={Download} size="sm" />{p.state === 'partly' ? 'Go on' : 'Download'}</Button>}
              {!busy && p.here > 0 && <Button size="sm" variant="ghost" iconOnly aria-label={`Remove ${name.toLowerCase()}`} onClick={() => onRemove(p.id)}><Icon icon={Trash2} size="sm" /></Button>}
            </SettingRow>
          )
        })}
      </div>
    </Part>
  )
}

function WhileYouTalk() {
  const stops = useSetting('voice.bargeIn', true)
  return (
    <Part title="While you talk">
      <div className="d-settings">
        <SettingRow icon={Hand} label="Stop when I speak" desc={stops ? 'Speak over it and it stops at once. What you did not hear, it does not think it said.' : 'The microphone is closed while it speaks.'}
          details="Turn it off on loudspeakers without echo cancelling, where Demido would hear itself and stop." changed={!stops} onReset={() => setSetting('voice.bargeIn', undefined)}>
          <Switch label="Stop when I speak" checked={stops} onChange={(on) => setSetting('voice.bargeIn', on)} />
        </SettingRow>
        <SettingRow icon={Hourglass} label="It waits while you think" desc="It answers when your sentence is finished, not at the first silence. Enter ends the wait." />
        <SettingRow icon={Languages} label="It speaks English" desc="It understands 25 languages." />
      </div>
    </Part>
  )
}

function Voices({ status }: { status: VoiceStatus }) {
  const voice = useSetting<string>('voice.real', FIRST)
  const { heard, play, say } = useHear()
  const [words, setWords] = useDraft('voice/sample', '')
  const group = useId()
  return (
    <Part title="Demido’s voice" note="Each is made from a recording that its speaker gave for this, through Kyutai. No voice is made from anyone who did not agree to it. A character may have a voice of its own.">
      <div className="d-settings" role="radiogroup" aria-label="Demido’s voice">
        {status.voices.map((v) => {
          const name = voiceName(status.voices, v.id), how = heard?.id === v.id ? heard.how : null, says = how === 'starting' || how === 'saying'
          return (
            <div key={v.id} className="d-setting">
              <label className="voice-one__name"><input className="d-radio" type="radio" name={group} checked={voice === v.id} onChange={() => setSetting('voice.real', v.id)} />{name}</label>
              <div className="d-setting__control">
                {status.ready && <Button size="sm" pressed={says} aria-label={says ? `Stop ${name}` : `Hear ${name}`} onClick={() => say(v.id, words || SAMPLE)}><Icon icon={says ? Square : Play} size="sm" />{how === 'starting' ? 'Starting…' : says ? 'Stop' : 'Hear it'}</Button>}
                {v.present ? <Button variant="ghost" size="sm" pressed={how === 'recording'} aria-label={how === 'recording' ? `Stop the speaker of ${name}` : `Hear the speaker of ${name}`} onClick={() => play(v.id)}>{how === 'recording' ? 'Stop' : 'Its speaker'}</Button> : <span className="voice-one__none">Not downloaded</span>}
              </div>
            </div>
          )
        })}
      </div>
      {status.ready && <label className="d-field voice-sample"><span className="d-field__label">What it says to be heard</span><input className="d-input" maxLength={LONGEST_SAMPLE} placeholder={SAMPLE} value={words} onChange={(e) => setWords(e.target.value)} /></label>}
    </Part>
  )
}

function Dictated() {
  const tidy = useSetting<string>('voice.tidy', 'words')
  const said: Record<string, string> = {
    words: 'Only sounds and repeated words are taken out. Nothing is added or changed.',
    model: 'A model on this computer also takes out false starts. It takes half a second longer, and a small one may take out words you meant.',
    off: 'Every sound is written as it was heard.',
  }
  return (
    <Part title="Dictation" note="With the microphone in a session’s message box. What you dictate is turned into text and tidied on this computer.">
      <div className="d-settings">
        <SettingRow wide icon={PenLine} label="What is written" desc={said[tidy]} details="“As said”, beside the microphone, puts the last sentence back as you said it. With a model, the session’s own tidies it when it is loaded on this computer, or else one that is, and what it gives is used only if it did nothing but take words out."
          changed={tidy !== 'words'} onReset={() => setSetting('voice.tidy', undefined)}>
          <Select label="How dictation is tidied" value={tidy} onChange={(v) => setSetting('voice.tidy', v)} options={[{ value: 'words', label: 'Without “uh” and “um”' }, { value: 'model', label: 'Tidied by a model' }, { value: 'off', label: 'Word for word' }]} />
        </SettingRow>
      </div>
    </Part>
  )
}

function VoiceDetails({ status, onRemove }: { status: VoiceStatus; onRemove: () => void }) {
  const here = status.parts.reduce((n, p) => n + p.here, 0)
  return (
    <>
      <Fold id="voice.made" title="Made by">
        <FactList>
          <Fact name="Hears" title="Parakeet TDT 0.6B v3, by NVIDIA, CC BY 4.0">Parakeet, NVIDIA</Fact>
          <Fact name="Speaks" title="Pocket TTS, by Kyutai, CC BY 4.0">Pocket TTS, Kyutai</Fact>
          <Fact name="Voices" title="Donated by their speakers through Kyutai, CC0">Donated, CC0</Fact>
          <Fact name="Ends of sentences" title="Smart Turn v3.2, by Pipecat, BSD-2-Clause">Smart Turn</Fact>
          <Fact name="Notices speech" title="Silero VAD, MIT">Silero VAD</Fact>
          {status.whisper && <Fact name="Listens again" title="Whisper turbo, by OpenAI, MIT">Whisper, OpenAI</Fact>}
        </FactList>
      </Fold>
      <Fold id="voice.files" title="Files">
        <FactList>
          <Fact name="On this computer">{here ? shortSize(here) : 'None yet'}</Fact>
          {!status.ready && <Fact name="Missing">{shortSize(status.missing_bytes)}</Fact>}
          <Fact name="Folder" title={status.folder}>{status.folder.split(/[\\/]/).filter(Boolean).at(-1) ?? status.folder}</Fact>
        </FactList>
        <div className="app-row">
          <Button size="sm" onClick={() => void copyText(status.folder)}>Copy the folder’s path</Button>
          {here > 0 && !status.downloading && <Button size="sm" variant="ghost" onClick={onRemove}>Remove them all…</Button>}
        </div>
      </Fold>
    </>
  )
}

export const feature: Feature = {
  id: 'voice', title: 'Voice', icon: AudioLines, group: 'library', order: 3, path: 'voice', Page: VoicePage,
  immersive: ['voice/talk'],
  settings: [
    {
      id: 'voice', title: 'Voice', order: 6,
      settings: [
        {
          id: 'voice.bargeIn', type: 'switch', label: 'Stop when I speak', default: true,
          desc: 'In voice mode, Demido stops talking the moment you speak.',
          details: 'On (default): you can interrupt. What Demido had not said yet is dropped, so it knows what you heard. Off: the microphone is closed while Demido speaks. Turn it off on loudspeakers without echo cancelling, where Demido would hear itself and stop.',
        },
      ],
    },
  ],
}
