/* Voice (DECISIONS V7): talking with Demido, what that needs, how it sounds, and dictation. The talk itself is a screen of its
   own that takes the whole window: `/voice/talk` (live.tsx). */
import { useCallback, useEffect, useId, useState } from 'react'
import { Route, Routes, useNavigate } from 'react-router'
import { AudioLines, Box, Download, Ear, Globe, Hand, Hourglass, House, Languages, PenLine, Play, Square } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { onCoreEvent } from '@/data/core'
import { useModelChoices } from '@/data/model-choices'
import { useCalled } from '@/data/model-names'
import { costsMoney } from '@/data/providers'
import { setSetting, useSetting } from '@/data/settings'
import { downloadVoice, voiceStatus, type VoiceStatus } from '@/data/voice'
import { elsewhere } from '@/features/sessions/controls'
import { Inside, Part } from '@/features/tools/part'
import { Button, Icon, Select, SettingRow, Signal, Skeleton, Switch } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { shortSize } from '@/ui/format'
import { Fact, FactList, Fold } from '@/ui/list'
import { Main, Screen } from '@/ui/screen'
import { VoiceMode } from './live'
import { Microphone } from './microphone'
import { FIRST, useHear, voiceName } from './voices'
import { useAnswers, useGone, useWeb, wordsGo } from './where'
import './voice.css'

function VoicePage() {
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
    const offs = [onCoreEvent('voice.downloaded', () => void read()), onCoreEvent('voice.download_failed', (e) => { void read(); setFailed(String(e.data.problem)) })]
    return () => offs.forEach((off) => off())
  }, [read])
  const download = (second: boolean) => { setFailed(null); downloadVoice(second).then(setStatus, (e: Error) => setFailed(e.message)) }
  return { status, error, failed, read, download }
}

function VoiceHome() {
  const navigate = useNavigate()
  const { status, error, failed, read, download } = useStatus()
  return (
    <Screen name="voice" list={false} details={status && <VoiceDetails status={status} />}>
      <Main app={{ icon: AudioLines, title: 'Voice' }}>
        <Inside>
          {!status ? error ? <Signal level="caution" actions={<Button size="sm" onClick={() => void read()}>Try again</Button>}>What is here for voice could not be read. {error}</Signal> : <Skeleton rows={6} lead />
            : <>
              <Start status={status} failed={failed} download={download} talk={() => navigate('/voice/talk')} />
              <div className="app-cols">
                <div><Needs status={status} download={download} /><WhileYouTalk /></div>
                <div><Voices status={status} /><Dictated /></div>
              </div>
            </>}
        </Inside>
      </Main>
    </Screen>
  )
}

/** How it stands at a glance, the one thing to do now, and who hears what is said. */
function Start({ status, failed, download, talk }: { status: VoiceStatus; failed: string | null; download: (second: boolean) => void; talk: () => void }) {
  const navigate = useNavigate()
  const answers = useAnswers()
  const web = useWeb()
  const d = status.downloading
  const gone = useGone(useSetting<string>('voice.model', ''))
  const words = answers && !answers.none && !gone ? wordsGo(answers.model, web) : null
  const [title, text] = d ? ['Getting ready', `${shortSize(d.done)} of ${shortSize(d.total)}`]
    : !status.ready ? ['Talk with Demido, hands free', `Its parts for hearing and speaking come first: ${shortSize(status.missing_bytes)}.`]
    : answers?.none ? ['There is no model to answer you', 'Get one for this computer, or choose one at a provider.']
    : gone ? ['The model you chose is not here any more', 'Choose another below, or let Demido take one that is here.']
    : ['Ready to talk', 'Speak as you would to a person. It answers aloud.']
  return (
    <section className="d-card voice-start" aria-label="Talk with Demido">
      <div className="voice-start__top">
        <span className="voice-start__art" data-ready={status.ready && !answers?.none && !gone ? '' : undefined}><Icon icon={AudioLines} size="xl" /></span>
        <div className="voice-start__said"><p className="voice-start__title">{title}</p><p className="voice-start__text" role={d ? 'status' : undefined}>{text}</p></div>
        {d || status.problem ? null
          : !status.ready ? <Button variant="primary" onClick={() => download(false)}><Icon icon={Download} />Download</Button>
          : answers?.none ? <Button variant="primary" onClick={() => navigate('/models')}><Icon icon={Box} />Get a model</Button>
          : gone ? <Button variant="primary" onClick={() => setSetting('voice.model', undefined)}>Let Demido choose</Button>
          : <Button variant="primary" onClick={talk}><Icon icon={AudioLines} />Talk</Button>}
      </div>
      {d && d.total > 0 && <div className="d-meter" role="progressbar" aria-valuenow={Math.round((d.done / d.total) * 100)} aria-valuemin={0} aria-valuemax={100} aria-label="Downloaded"><span style={{ '--d-meter': `${(d.done / d.total) * 100}%` } as React.CSSProperties} /></div>}
      {status.problem && <Signal level="caution">{status.problem}</Signal>}
      {failed && !d && <Signal level="caution" actions={<Button size="sm" onClick={() => download(status.ready)}>Try again</Button>}>The download did not finish. {failed}</Signal>}
      <p className="voice-start__goes" data-out={words?.out ? '' : undefined}><Icon icon={words?.out ? Globe : House} size="sm" /><span>What you say becomes text on this computer, and Demido’s voice is made here. {words?.text}</span></p>
    </section>
  )
}

/** What a talk is made of: each part, whether it is there, and how to get it. */
function Needs({ status, download }: { status: VoiceStatus; download: (second: boolean) => void }) {
  const chosen = useSetting<string>('voice.model', '')
  const choices = useModelChoices()
  const called = useCalled()
  const gone = useGone(chosen)
  const answers = useAnswers()
  const d = status.downloading
  const model = gone ? 'It is not here any more. Choose another.'
    : chosen ? `For a new talk. One you go on with keeps its own.${costsMoney(chosen) ? ` ${elsewhere(chosen)} charges for each answer.` : ''}`
    : answers?.model ? `Now ${called(answers.model)}. A small model answers sooner, a large one is right more often.` : 'A small model answers sooner, a large one is right more often.'
  return (
    <Part title="What it needs">
      <div className="d-settings">
        <Microphone />
        <SettingRow icon={Ear} label="Hearing and speaking" desc={status.ready ? 'On this computer.' : d ? 'On its way.' : `Not on this computer yet: ${shortSize(status.missing_bytes)}, from their makers, each file checked.`} />
        <SettingRow wide icon={Box} label="A model that answers" desc={model}>
          <Select label="The model that answers" value={chosen} onChange={(v) => setSetting('voice.model', v)}
            options={[{ value: '', label: 'One on this computer' }, ...choices, ...(chosen && !choices.some((c) => c.value === chosen) ? [{ value: chosen, label: gone ? `${called(chosen)}, not here now` : called(chosen) }] : [])]} />
        </SettingRow>
        {status.ready && (
          <SettingRow icon={Ear} label="A second listener" desc={status.whisper ? 'On this computer. It listens again where the first heard speech and no words.' : `Not needed. It listens again where the first heard speech and no words, and takes a second longer: ${shortSize(status.whisper_bytes)}.`}
            details="The first listener is Parakeet. Now and then it misses what was said; Whisper turbo is then asked too.">
            {!status.whisper && <Button size="sm" disabled={Boolean(d)} onClick={() => download(true)}><Icon icon={Download} size="sm" />{d ? 'On its way' : 'Download'}</Button>}
          </SettingRow>
        )}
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
  const { playing, hear } = useHear()
  const group = useId()
  return (
    <Part title="Demido’s voice" note="Each is made from a recording that its speaker gave for this, through Kyutai. No voice is made from anyone who did not agree to it. A character may have a voice of its own.">
      <div className="d-settings" role="radiogroup" aria-label="Demido’s voice">
        {status.voices.map((v) => {
          const name = voiceName(status.voices, v.id), on = playing === v.id
          return (
            <div key={v.id} className="d-setting">
              <label className="voice-one__name"><input className="d-radio" type="radio" name={group} checked={voice === v.id} onChange={() => setSetting('voice.real', v.id)} />{name}</label>
              <div className="d-setting__control">
                {v.present ? <Button variant="ghost" size="sm" pressed={on} aria-label={on ? `Stop the speaker of ${name}` : `Hear the speaker of ${name}`} onClick={() => hear(v.id)}><Icon icon={on ? Square : Play} size="sm" />{on ? 'Stop' : 'Hear the speaker'}</Button> : <span className="voice-one__none">Not downloaded</span>}
              </div>
            </div>
          )
        })}
      </div>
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

function VoiceDetails({ status }: { status: VoiceStatus }) {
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
          <Fact name="On this computer">{status.ready ? 'All of them' : 'Not all yet'}</Fact>
          {!status.ready && <Fact name="Missing">{shortSize(status.missing_bytes)}</Fact>}
          <Fact name="Folder" title={status.folder}>{status.folder.split(/[\\/]/).filter(Boolean).at(-1) ?? status.folder}</Fact>
        </FactList>
        <div><Button size="sm" onClick={() => void copyText(status.folder)}>Copy the folder’s path</Button></div>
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
