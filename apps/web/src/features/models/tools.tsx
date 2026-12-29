/* How a model on this computer uses tools: tried on it, in which words it is asked (DECISIONS L30), and trying it again. */
import { ArrowRightLeft, ListChecks, Wrench } from 'lucide-react'
import { stopTrying, tryModel, useLocal, type LocalModel } from '@/data/local-models'
import { toast } from '@/data/toasts'
import { Button, Section, SettingRow } from '@/ui'
import { dayMonth } from '@/ui/format'
import { Bar } from './parts'
import { measuredOf } from './words'

/** The two questions of a turn with tools, in each of the words a model can be asked in. */
const ASK: Record<string, string> = {
  whether: '“Does the request need a tool? Most do not.”',
  which: '“Which tool does the request need?”',
  can_you: '“Can you answer from what you know? If not, which tool?”',
}
const NEXT: Record<string, string> = {
  whether: '“Is another tool needed? Mostly not.”',
  still: '“Does a part of the request still need a tool?”',
  before: '“Must something still be looked up or worked out first?”',
}
const score = (s: [number, number] | undefined) => (s ? `${s[0]} of ${s[1]}` : 'not tried')

/** Every wording of one question with how it did, the one in use first. */
function Wordings({ title, words, used, did }: { title: string; words: Record<string, string>; used: string; did: Record<string, [number, number]> }) {
  return (
    <>
      <p>{title}</p>
      <ul className="mdl-words">
        {[used, ...Object.keys(words).filter((k) => k !== used)].map((k) => <li key={k} data-used={k === used ? '' : undefined}><span>{words[k] ?? k}</span><span>{score(did[k])}</span></li>)}
      </ul>
    </>
  )
}

export const tryTools = (id: string) => void tryModel(id).catch((e: Error) => toast(e.message, undefined, 'task-failed'))

export function ToolsPart({ m, canLoad }: { m: LocalModel; canLoad: boolean }) {
  const trying = useLocal((s) => s.trying[m.id])
  const t = m.tried, right = measuredOf(m)
  const may = m.chooses && m.chooses.listed * 18 >= 16 * m.chooses.of && m.chooses.moved * 18 >= 16 * m.chooses.of
  return (
    <Section title="How it uses tools">
      <div className="d-settings">
        <SettingRow icon={Wrench} label={right ? `Right in ${right.right} of ${right.of} requests` : trying ? 'Being tried now' : 'Not tried yet'}
          desc={trying ? <>{trying.of > 1 ? `${trying.done} of ${trying.of} short requests.` : 'Starting.'} A minute or two; it stops if you ask it anything.</>
            : t ? `Tried on ${dayMonth(t.tried_at)}, in ${Math.max(1, Math.round(t.took_ms / 1000))} s. It is asked in the words it did best in.`
              : 'A minute or two, on 26 short requests with a clock and a calculator. Nothing is searched or sent.'}
          details={t ? <><Wordings title="Asked before a tool:" words={ASK} used={t.ask} did={t.asks} /><Wordings title="Asked after a result, whether another is needed:" words={NEXT} used={t.ask_next} did={t.asks_next} /></>
            : <p>Demido tries it to ask it in the words it uses tools best in. It also happens by itself once a model is downloaded, or after its first answer.</p>}>
          {trying ? <Button size="sm" onClick={() => void stopTrying(m.id)}>Stop</Button> : <Button size="sm" disabled={!canLoad} onClick={() => tryTools(m.id)}>{t ? 'Try again' : 'Try it'}</Button>}
        </SettingRow>
        {trying && trying.of > 1 && <div className="mdl-under"><Bar part={(trying.done / trying.of) * 100} label="How far the trial is" /></div>}
        {m.chooses && (
          <SettingRow icon={ListChecks} label="Choosing a model for work" desc={may ? 'It may choose which model does a piece of work.' : 'It may not choose: Demido’s own rules decide for it.'}
            details={<p>Eighteen pieces of work, with the list of models in two orders. With 16 or more right both ways it may choose a model for copying work.</p>}>
            <span className="mdl-value">{m.chooses.listed} and {m.chooses.moved} of {m.chooses.of}</span>
          </SettingRow>
        )}
        {m.copies && (
          <SettingRow icon={ArrowRightLeft} label="Copying work" desc="Whether it may take copying work from a slower model."
            details={<p>Ten tasks with known answers, in a conversation of their own.</p>}>
            <span className="mdl-value">{m.copies[0]} of {m.copies[1]} right</span>
          </SettingRow>
        )}
      </div>
    </Section>
  )
}
