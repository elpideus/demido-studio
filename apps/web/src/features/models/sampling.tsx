/* How a model picks its words: what its maker recommends, thinking and not, or the person's own settings in its place. */
import { useEffect, useState } from 'react'
import { Brain, MessageSquare } from 'lucide-react'
import { readModelSettings, resetModelSettings, saveModelSettings, type Chosen, type ModelSettings, type Sampling } from '@/data/local-models'
import { Button, Dialog, Section, SettingRow, Signal, Skeleton } from '@/ui'
import { isSend } from '@/ui/keys'
import { SetsRow, useSets } from './sets'

/** The settings a model picks its words with, by their names, with what each means and may be. */
const KNOBS: { key: keyof Sampling; name: string; hint: string; whole?: boolean; low: number; high: number }[] = [
  { key: 'temperature', name: 'Temperature', hint: 'How freely it picks: 0 is always the likeliest word.', low: 0, high: 2 },
  { key: 'top_p', name: 'Top-p', hint: 'It picks among the likeliest words that together make up this much of the chance.', low: 0, high: 1 },
  { key: 'top_k', name: 'Top-k', hint: 'It picks among this many of the likeliest words. 0: no such limit.', whole: true, low: 0, high: 1000 },
  { key: 'min_p', name: 'Min-p', hint: 'A word is let in only if it is at least this likely, against the likeliest.', low: 0, high: 1 },
  { key: 'presence_penalty', name: 'Presence penalty', hint: 'How much less it picks a word it has used already: against going round.', low: -2, high: 2 },
  { key: 'repeat_penalty', name: 'Repeat penalty', hint: 'How much less it picks a word for each time it used it lately. 1: not at all.', low: 0.5, high: 2 },
]
type Which = 'thinking' | 'plain'
const WHEN: Record<Which, string> = { thinking: 'When it thinks', plain: 'When it does not' }

/** A set of settings in a line: "temperature 0.6 · top-p 0.95 · top-k 20". */
export const inWords = (s: Sampling) => KNOBS.filter((k) => s[k.key] !== undefined).map((k) => `${k.name.toLowerCase()} ${s[k.key]}`).join(' · ')

function fromWords(c: Chosen, maker: string | null): string {
  if (c.from === 'yours') return 'Yours, the rest its maker’s'
  if (c.from === 'maker') return `As ${maker ?? 'its maker'} says`
  return c.from === 'file' ? 'As its file says' : 'The runtime’s own'
}

type Typed = Record<keyof Sampling, string>
/** Whether what was typed for a setting can be one. Nothing typed can: it is then its maker's. */
function wrong(k: (typeof KNOBS)[number], typed: Typed): boolean {
  const v = typed[k.key].trim().replace(',', '.')
  const n = Number(v)
  return v !== '' && (Number.isNaN(n) || n < k.low || n > k.high || Boolean(k.whole && !Number.isInteger(n)))
}
const read = (typed: Typed) => Object.fromEntries(KNOBS.filter((k) => typed[k.key].trim() !== '').map((k) => [k.key, Number(typed[k.key].trim().replace(',', '.'))])) as Sampling

/** Changing a model's settings, its usual ones or a saved set: for each way of answering, any may be left to its maker. */
function SettingsDialog({ s, set, onDone }: { s: ModelSettings; set: { id: string; name: string } | null; onDone: (now: ModelSettings | null) => void }) {
  const start = (which: Which) => Object.fromEntries(KNOBS.map((k) => [k.key, s.yours[which][k.key]?.toString() ?? ''])) as Typed
  const [typed, setTyped] = useState({ thinking: start('thinking'), plain: start('plain') })
  const [saving, setSaving] = useState(false)
  const bad = KNOBS.filter((k) => wrong(k, typed.thinking) || wrong(k, typed.plain))
  const yours = Object.keys(s.yours.thinking).length + Object.keys(s.yours.plain).length > 0
  const save = async () => {
    if (bad.length || saving) return
    setSaving(true)
    const now = await saveModelSettings(s.model, read(typed.thinking), read(typed.plain), set?.id)
    setSaving(false)
    if (now) onDone(now)
  }
  // What a setting left empty is: its maker's, or else the file's or the runtime's.
  const under = (which: Which, k: keyof Sampling) => (s.maker?.[which][k] ?? s.in_file[k] ?? s.runtime[k])
  return (
    <Dialog open wide onOpenChange={(o) => !o && onDone(null)} title={set ? `“${set.name}”` : 'How it picks its words'}
      text={<>Each setting you leave empty is {s.maker ? `${s.maker.who}’s` : 'the runtime’s'}, shown in grey. These are for the answers you read; Demido’s own short questions to the model keep theirs.</>}
      actions={<>
        {yours && <Button variant="ghost" onClick={async () => onDone(set ? await saveModelSettings(s.model, {}, {}, set.id) : await resetModelSettings(s.model))}>{s.maker ? `Use ${s.maker.who}’s again` : 'Use the runtime’s again'}</Button>}
        <Button onClick={() => onDone(null)}>Cancel</Button>
        <Button variant="primary" disabled={bad.length > 0 || saving} onClick={() => void save()}>{saving ? 'Keeping them…' : 'Keep these'}</Button>
      </>}>
      <form className="mdl-knobs" onSubmit={(e) => { e.preventDefault(); void save() }} onKeyDown={(e) => { if (isSend(e) && (e.target as Element).tagName === 'INPUT') { e.preventDefault(); void save() } }}>
        <span /><small>{WHEN.thinking}</small><small>{WHEN.plain}</small>
        {KNOBS.map((k) => (
          <div key={k.key}>
            <span><b>{k.name}</b><small>{k.hint}</small></span>
            {(['thinking', 'plain'] as const).map((which) => (
              <input key={which} className="d-input" inputMode="decimal" aria-label={`${k.name}, ${WHEN[which].toLowerCase()}`} aria-invalid={wrong(k, typed[which]) || undefined} placeholder={under(which, k.key)?.toString() ?? ''}
                value={typed[which][k.key]} onChange={(e) => setTyped({ ...typed, [which]: { ...typed[which], [k.key]: e.target.value } })} />
            ))}
          </div>
        ))}
      </form>
      {bad.length > 0 && <Signal level="caution">{bad.map((k) => `${k.name} is ${k.whole ? 'a whole number ' : ''}from ${k.low} to ${k.high}`).join('. ')}.</Signal>}
    </Dialog>
  )
}

/** The two ways a model answers, with what it picks its words by in each, and who says so. `asked`: opened from the menu. */
export function SamplingPart({ id, asked, onAsked }: { id: string; asked: boolean; onAsked: () => void }) {
  const [at, setAt] = useState<{ of: string | null; s: ModelSettings } | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [turn, setTurn] = useState(0)
  const sets = useSets(id)
  const set = sets.now?.sets.find((x) => x.id === sets.now?.chosen) ?? null
  const which = set?.id ?? null, changed = set?.changed_at
  useEffect(() => {
    let alive = true
    setError(null)
    readModelSettings(id, which).then((r) => { if (alive) setAt({ of: which, s: r }) }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [id, which, changed, turn])
  // Those of the set chosen before stay in sight until the new ones are read; they are not changed.
  const s = at?.s ?? null, ready = at?.of === which
  const [editing, setEditing] = useState(false)
  useEffect(() => { if (asked && ready) { setEditing(true); onAsked() } }, [asked, ready, onAsked])
  const maker = s?.maker ?? null
  const about = maker
    ? <p>{maker.how === 'card' ? `${maker.who} says so on its model card` : `${maker.who} put them in the model’s own settings file`}{maker.read_on ? `, read on ${maker.read_on}` : ''}: <a href={maker.source} target="_blank" rel="noreferrer noopener">{maker.source.replace('https://', '')}</a>.{maker.found ? ` ${maker.found}` : ''}</p>
    : s && <p>Demido knows nothing its maker recommends{Object.keys(s.in_file).length ? '; the file carries settings of its own, which the runtime takes' : ', so the runtime’s own settings apply'}.</p>
  return (
    <Section title="How it picks its words" about={about || undefined} action={s ? <Button size="sm" disabled={!ready} onClick={() => setEditing(true)}>Change…</Button> : undefined}>
      {error ? <Signal level="caution" actions={<Button size="sm" onClick={() => setTurn((n) => n + 1)}>Try again</Button>}>These settings could not be read. {error}</Signal> : (
        <div className="d-settings">
          <SetsRow id={id} sets={sets} />
          {!s ? <Skeleton rows={2} lead /> : (['thinking', 'plain'] as const).map((way) => (
            <SettingRow key={way} icon={way === 'thinking' ? Brain : MessageSquare} label={WHEN[way]} desc={inWords(s[way].in_effect) || 'Nothing is set.'}><span className="mdl-value">{fromWords(s[way], maker?.who ?? null)}</span></SettingRow>
          ))}
        </div>
      )}
      {editing && s && <SettingsDialog s={s} set={set} onDone={(now) => { setEditing(false); if (now) setAt({ of: which, s: now }) }} />}
    </Section>
  )
}
