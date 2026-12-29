import { useEffect, useState } from 'react'
import { Route, Routes, useNavigate } from 'react-router'
import { AudioLines, Download, Hand, Hourglass, Languages, Play } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { onCoreEvent } from '@/data/core'
import { setSetting, useSetting } from '@/data/settings'
import { useModelChoices } from '@/data/model-choices'
import { downloadVoice, voiceStatus, type VoiceStatus } from '@/data/voice'
import { About, Button, Glyph, Icon, Page, Section, Select, Signal, Brief } from '@/ui'
import { VoiceMode } from './live'

/* The Voice feature has two screens: this page, and voice mode, which takes the whole window. */
function VoicePage() {
  return (
    <Routes>
      <Route path="talk" element={<VoiceMode />} />
      <Route path="*" element={<VoiceHome />} />
    </Routes>
  )
}

const mb = (bytes: number) => `${Math.round(bytes / 1_000_000)} MB`

/** Voice (DECISIONS V7): its files downloaded on demand, four donated voices, and voice mode. */
function VoiceHome() {
  const navigate = useNavigate()
  const [status, setStatus] = useState<VoiceStatus | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const voice = useSetting<string>('voice.real', '2181')
  const model = useSetting<string>('voice.model', '')
  const tidy = useSetting<string>('voice.tidy', 'words')
  const choices = useModelChoices()
  const read = () => voiceStatus().then(setStatus, (e: Error) => setProblem(e.message))
  useEffect(() => { void read() }, [])
  // While a download runs, how far it has got; and when it ends, what there is.
  useEffect(() => {
    if (!status?.downloading) return
    const t = window.setInterval(() => void read(), 1000)
    return () => window.clearInterval(t)
  }, [status?.downloading])
  useEffect(() => {
    const offs = ['voice.downloaded', 'voice.download_failed'].map((k) => onCoreEvent(k, (e) => {
      void read()
      if (k === 'voice.download_failed') setProblem(String(e.data.problem))
    }))
    return () => offs.forEach((o) => o())
  }, [])
  const start = (whisper: boolean) => { setProblem(null); downloadVoice(whisper).then(setStatus, (e: Error) => setProblem(e.message)) }
  const d = status?.downloading
  return (
    <Page narrow title="Voice" lead="Talk with Demido. Nothing you say leaves this computer." about="Speech is turned into text on this computer, and Demido's voice is made here too.">
      <Section title="Voice mode" hint="A conversation, hands free.">
        <div className="d-card voice-hero"><div className="d-card__body app-stack">
          {!status && !problem && <p className="app-empty"><Glyph name="task-running" busy /> Reading…</p>}
          {status?.problem && <Signal level="caution">{status.problem}</Signal>}
          {status && !status.problem && (
            <div className="voice-hero__top">
              <span className="voice-hero__art" data-ready={status.ready ? '' : undefined}><Icon icon={AudioLines} size="xl" /></span>
              <div className="voice-hero__said">
                <p className="voice-hero__title">{status.ready ? 'Ready to talk' : d ? 'Downloading its parts' : 'Its parts come first'}</p>
                <p className="voice-hero__sub">
                  {status.ready ? 'Hands free, on this computer.' : d ? `${d.file || '…'} · ${mb(d.done)} of ${mb(d.total)}` : `${mb(status.missing_bytes)}, from their makers, each checked.`}
                  {!status.ready && <About label="What is downloaded">A speech detector, a model that hears when your sentence is finished, one that turns speech into text, and one that speaks.</About>}
                </p>
              </div>
              {status.ready
                ? <Button variant="primary" onClick={() => navigate('/voice/talk')}><Icon icon={AudioLines} />Open voice mode</Button>
                : !d && <Button variant="primary" onClick={() => start(false)}><Icon icon={Download} />Download</Button>}
            </div>
          )}
          {d && d.total > 0 && <div className="d-meter" role="progressbar" aria-valuenow={Math.round((d.done / d.total) * 100)} aria-valuemin={0} aria-valuemax={100} aria-label="Downloaded"><span style={{ '--d-meter': `${(d.done / d.total) * 100}%` } as React.CSSProperties} /></div>}
          <ul className="voice-hero__facts">
            <li><Icon icon={Hourglass} size="sm" />Waits while you think<About label="When it answers">Demido answers when your sentence is finished. If you stop to think, it waits; “Answer now” ends the wait.</About></li>
            <li><Icon icon={Hand} size="sm" />Stops when you speak<About label="When you speak over it">Speak while it talks and it stops at once. What you did not hear is taken out of the conversation.</About></li>
            <li><Icon icon={Languages} size="sm" />Speaks English, understands 25 languages</li>
          </ul>
          {problem && <Signal level="caution">{problem}</Signal>}
        </div></div>
      </Section>

      <Section title="Demido's voice" hint="Voices donated by volunteers for this use (CC0), through Kyutai.">
        <div className="d-settings">
          {(status?.voices ?? []).map((v, i) => (
            <label key={v.id} className="d-setting" style={{ cursor: 'default' }}>
              <div className="d-setting__text">
                <span className="d-setting__label"><input className="d-radio" type="radio" name="voice" checked={voice === v.id} onChange={() => setSetting('voice.real', v.id)} />Voice {i + 1} <span className="d-text-tertiary">({v.id})</span></span>
              </div>
              <div className="d-setting__control">{v.present && <Button variant="ghost" size="sm" onClick={(e) => { e.preventDefault(); void new Audio(`/api/v1/voice/voices/${v.id}`).play() }}><Icon icon={Play} size="sm" />Hear the speaker</Button>}</div>
            </label>
          ))}
        </div>
        <Brief className="d-type-caption d-text-secondary" text={"\"Hear the speaker\" plays the volunteer's own recording, which Demido's voice is made from. A voice is never made from a recording of anyone who did not agree to it."} />
      </Section>

      <Section title="The model that answers" hint="For a new conversation. One you go back to keeps its own.">
        <div className="d-card"><div className="d-card__body app-stack">
          <div className="d-field"><span className="d-field__label">Model</span>
            <Select label="The model that answers in voice mode" value={choices.some((c) => c.value === model) ? model : ''} onChange={(v) => setSetting('voice.model', v)}
              options={[{ value: '', label: 'One that is loaded, or else the first on this computer' }, ...choices]} /></div>
          <Brief className="d-type-caption d-text-secondary" text={"A small model answers sooner; a larger one says more that is right. One through an API costs what that provider charges for each answer."} />
        </div></div>
      </Section>

      <Section title="Dictation" hint="The microphone in a session's message box.">
        <div className="d-card"><div className="d-card__body app-stack">
          <div className="d-field"><span className="d-field__label">What is written</span>
            <Select label="How dictation is tidied" value={tidy} onChange={(v) => setSetting('voice.tidy', v)}
              options={[
                { value: 'words', label: 'Without "uh", "um" and words said twice' },
                { value: 'model', label: 'And without false starts, by a model on this computer' },
                { value: 'off', label: 'Word for word, as it was said' },
              ]} /></div>
          <Brief className="d-type-caption d-text-secondary" text={"Only words are taken out: nothing is added or changed, and \"As said\" beside the microphone puts the last sentence back as you said it. With a model, the session's own tidies it when it is loaded on this computer, else one that is; what it gives is used only if it took words out and did nothing else. It is half a second slower, and nothing leaves this computer. A small model may take out words you meant: measured on 250 recordings, the rules alone came closest but for Qwen3 4B, which took out a few more meant words (research note 65)."} />
        </div></div>
      </Section>

      {status?.ready && (
        <Section title="When Demido does not catch you" hint="A second listener, for speech the first one hears nothing in.">
          <div className="d-card"><div className="d-card__body app-stack">
            <Brief className="" text={`Whisper turbo listens again when Parakeet hears nothing where there was speech. Parakeet writes down what you say; now and then it misses speech, and Whisper turbo is a second or so slower. ${status.whisper ? 'It is downloaded.' : `It is ${mb(status.whisper_bytes)} more.`}`} />
            {!status.whisper && !d && <div className="app-row"><Button onClick={() => start(true)}><Icon icon={Download} />Download Whisper turbo</Button></div>}
          </div></div>
        </Section>
      )}
    </Page>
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
