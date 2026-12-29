/* "On this computer", for real: the models in Demido's folder, and loading and unloading them through the core. */
import { Box, Power, PowerOff, Copy } from 'lucide-react'
import { useEffect, useState } from 'react'
import { deleteLocal, loadLocal, readFolders, setFolders, type ModelFolders, readModelSettings, setContext, setSetup, resetModelSettings, saveModelSettings, stopTrying, tryModel, unloadLocal, unloadsIn, useLocal, type Chosen, type LocalModel, type ModelSettings, type Sampling, type Tried, type Way } from '@/data/local-models'
import { toast } from '@/data/store'
import { declineSight, lendSight, readSeers, readSight, takeSightAway, trySight, useSight, type Seers, type SightState } from '@/data/sight'
import { useDownloads } from '@/data/hub'
import { open } from '@/desktop/store'
import { Button, Dialog, Facts, Glyph, Page, Segmented, Select, Signal, ContextMenu, Icon, Empty, Skeleton, Tip } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { isSend } from '@/ui/keys'

const MB = 1024 * 1024
export const size = (bytes: number) => (bytes >= 1024 * MB ? `${(bytes / 1024 / MB).toFixed(1)} GB` : `${Math.round(bytes / MB)} MB`)
const gb = (mib: number) => `${(mib / 1024).toFixed(1)} GB`

/** A wait in words, rounded up: "in 5 min", "in 40 s". */
function wait(seconds: number): string {
  return seconds > 90 ? `${Math.ceil(seconds / 60)} min` : `${seconds} s`
}

/** Re-draws every few seconds so that countdowns move. Asks nothing of anyone. */
function useNow(everyMs: number): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), everyMs)
    return () => clearInterval(t)
  }, [everyMs])
  return now
}

export function stateOf(m: LocalModel, waiting?: 'loading' | 'unloading'): { glyph: string; words: string; live: boolean } {
  if (waiting === 'unloading') return { glyph: 'model-loading', words: 'Unloading', live: false }
  if (waiting === 'loading' || m.state === 'loading') return { glyph: 'model-loading', words: 'Loading', live: false }
  return m.state === 'loaded' ? { glyph: 'model-loaded', words: 'Loaded', live: true } : { glyph: 'model-unloaded', words: 'Not loaded', live: false }
}

/** How a model did at its trial of tools (L30), in the words chosen for it: what Demido recommends models by (IDEAS 120). */
function measuredOf(m: LocalModel): { right: number; of: number; rate: number } | null {
  if (!m.tried) return null
  const [a, b] = [m.tried.asks[m.tried.ask] ?? [0, 0], m.tried.asks_next[m.tried.ask_next] ?? [0, 0]]
  const [right, of] = [a[0] + b[0], a[1] + b[1]]
  return of > 0 ? { right, of, rate: right / of } : null
}

/** The folders models are found in (DECISIONS K38): Demido's own, the person's others, and where downloads go. */
export function FoldersDialog({ onClose }: { onClose: () => void }) {
  const [now, setNow] = useState<ModelFolders | null>(null)
  const [folders, setFoldersHere] = useState<string[]>([])
  const [downloadTo, setDownloadTo] = useState<string>('')
  const [adding, setAdding] = useState('')
  const [saving, setSaving] = useState(false)
  useEffect(() => { readFolders().then((f) => { setNow(f); setFoldersHere(f.folders.map((x) => x.path)); setDownloadTo(f.download_to ?? '') }, () => {}) }, [])
  const counted = (path: string) => now?.folders.find((f) => f.path === path)
  const save = async () => {
    setSaving(true)
    const kept = await setFolders(folders, downloadTo || null)
    setSaving(false)
    if (kept) onClose()
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Folders of models"
      text="Demido finds models in its own folder and in the folders of yours you add here: on another disk, or shared with other programs. It only reads yours: a model there is never deleted by Demido."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={saving || !now} onClick={() => void save()}>{saving ? 'Keeping…' : 'Keep'}</Button></>}>
      {!now ? <Skeleton rows={2} /> : (
        <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-12)' }}>
          <Facts rows={[['Demido’s own', now.own]]} />
          <ul className="d-list">
            {folders.map((f) => (
              <li key={f} className="app-row" style={{ gap: 'var(--d-space-8)' }}>
                <span className="d-mono" style={{ flex: 1, minWidth: 0, overflowWrap: 'anywhere' }}>{f}</span>
                <span className="d-type-caption d-text-tertiary">{counted(f) ? (counted(f)!.there ? `${counted(f)!.models} ${counted(f)!.models === 1 ? 'model' : 'models'}` : 'not there now') : 'new'}</span>
                <Button size="sm" variant="ghost" onClick={() => { setFoldersHere(folders.filter((x) => x !== f)); if (downloadTo === f) setDownloadTo('') }}>Take away</Button>
              </li>
            ))}
          </ul>
          <form className="app-row" style={{ gap: 'var(--d-space-8)' }} onSubmit={(e) => { e.preventDefault(); const p = adding.trim(); if (p && !folders.includes(p)) setFoldersHere([...folders, p]); setAdding('') }}>
            <input className="d-input d-input--mono" style={{ flex: 1 }} aria-label="A folder of yours, its whole path" placeholder="/mnt/disk/models" value={adding} onChange={(e) => setAdding(e.target.value)} />
            <Button type="submit" disabled={!adding.trim()}>Add</Button>
          </form>
          <Select label="Download models into" value={downloadTo} onChange={setDownloadTo} options={[{ value: '', label: 'Demido’s own folder' }, ...folders.map((f) => ({ value: f, label: f }))]} />
        </div>
      )}
    </Dialog>
  )
}

export function LocalList({ open, onOpen }: { open: string | null; onOpen: (id: string) => void }) {
  const list = useLocal((s) => s.list)
  const waiting = useLocal((s) => s.waiting)
  if (!list) return <Skeleton rows={3} lead />
  if (!list.models.length) return <Empty icon={Box} title="No model here yet" text="Download one from Discover, or put a GGUF file in the models folder." />
  // What Demido measured first (IDEAS 120): the best at its trial of tools, then those not tried yet, as they come.
  const ordered = [...list.models].sort((a, b) => (measuredOf(b)?.rate ?? -1) - (measuredOf(a)?.rate ?? -1))
  return (
    <ul className="d-list">
      {ordered.map((m) => {
        const s = stateOf(m, waiting[m.id])
        return (
          <li key={m.id}>
            <ContextMenu items={[
              { label: 'Open', lead: <Icon icon={Box} size="sm" />, onSelect: () => onOpen(m.id) },
              m.state === 'loaded'
                ? { label: 'Unload', lead: <Icon icon={PowerOff} size="sm" />, disabled: Boolean(waiting[m.id]), onSelect: () => void unloadLocal(m.id) }
                : { label: 'Load', lead: <Icon icon={Power} size="sm" />, disabled: Boolean(waiting[m.id]) || !list.engine.runtime || m.state === 'loading', onSelect: () => void loadLocal(m.id) },
              { kind: 'sep' },
              { label: 'Copy the name', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(m.id) },
            ]}>
            <button type="button" className="d-row" aria-current={m.id === open ? 'true' : undefined} onClick={() => onOpen(m.id)}>
              <span className="d-row__lead"><Glyph name={s.glyph} tone={s.live ? 'live' : undefined} busy={s.glyph === 'model-loading'} label={s.words} /></span>
              <span className="d-row__text"><span className="d-row__title">{m.id}</span><span className="d-row__sub">{size(m.size)} · {s.words.toLowerCase()}{m.needs_mb !== null ? ` · needs ${gb(m.needs_mb)}` : ''}{m.folder ? ` · in ${m.folder}` : ''}</span></span>
              {measuredOf(m) && <span className="d-row__meta"><Tip label={`Measured here: it used tools right in ${measuredOf(m)!.right} of ${measuredOf(m)!.of} requests of Demido's trial.`}><span className="d-badge">{measuredOf(m)!.right} of {measuredOf(m)!.of}</span></Tip></span>}
            </button>
            </ContextMenu>
          </li>
        )
      })}
    </ul>
  )
}

/** The settings a model picks its words with, by their names, with what each means and may be. */
const KNOBS: { key: keyof Sampling; name: string; hint: string; whole?: boolean; low: number; high: number; step: number }[] = [
  { key: 'temperature', name: 'Temperature', hint: 'How freely it picks: 0 is always the likeliest word.', low: 0, high: 2, step: 0.05 },
  { key: 'top_p', name: 'Top-p', hint: 'It picks among the likeliest words that together make up this much of the chance.', low: 0, high: 1, step: 0.01 },
  { key: 'top_k', name: 'Top-k', hint: 'It picks among this many of the likeliest words. 0: no such limit.', whole: true, low: 0, high: 1000, step: 1 },
  { key: 'min_p', name: 'Min-p', hint: 'A word is let in only if it is at least this likely, against the likeliest.', low: 0, high: 1, step: 0.01 },
  { key: 'presence_penalty', name: 'Presence penalty', hint: 'How much less it picks a word it has used already: against going round.', low: -2, high: 2, step: 0.1 },
  { key: 'repeat_penalty', name: 'Repeat penalty', hint: 'How much less it picks a word for each time it used it lately. 1: not at all.', low: 0.5, high: 2, step: 0.01 },
]

/** A set of settings in a line: "temperature 0.6 · top-p 0.95 · top-k 20". */
function inWords(s: Sampling): string {
  return KNOBS.filter((k) => s[k.key] !== undefined).map((k) => `${k.name.toLowerCase()} ${s[k.key]}`).join(' · ')
}

function fromWords(c: Chosen, maker: string | null): string {
  if (c.from === 'yours') return 'your own settings, the rest as its maker says'
  if (c.from === 'maker') return `as ${maker ?? 'its maker'} recommends`
  if (c.from === 'file') return 'as its file says: Demido sends nothing'
  return "the runtime's own: Demido sends nothing"
}

/** Changing a model's settings: for each way of answering, any setting may be left to its maker. */
function SettingsDialog({ s, onDone }: { s: ModelSettings; onDone: (now: ModelSettings | null) => void }) {
  const start = (which: 'thinking' | 'plain') => Object.fromEntries(KNOBS.map((k) => [k.key, s.yours[which][k.key]?.toString() ?? ''])) as Record<keyof Sampling, string>
  const [thinking, setThinking] = useState(() => start('thinking'))
  const [plain, setPlain] = useState(() => start('plain'))
  const [saving, setSaving] = useState(false)
  const read = (typed: Record<keyof Sampling, string>): Sampling => Object.fromEntries(KNOBS.filter((k) => typed[k.key].trim() !== '').map((k) => [k.key, Number(typed[k.key])])) as Sampling
  const bad = KNOBS.some((k) => [thinking, plain].some((typed) => {
    const v = typed[k.key].trim()
    if (v === '') return false
    const n = Number(v)
    return Number.isNaN(n) || n < k.low || n > k.high || (k.whole && !Number.isInteger(n))
  }))
  const save = async () => {
    if (bad || saving) return
    setSaving(true)
    const now = await saveModelSettings(s.model, read(thinking), read(plain))
    setSaving(false)
    if (now) onDone(now)
  }
  // What a setting left empty is: its maker's, or else the file's or the runtime's.
  const under = (which: 'thinking' | 'plain', k: keyof Sampling) => (s.maker?.[which][k] ?? s.in_file[k] ?? s.runtime[k])
  return (
    <Dialog open wide onOpenChange={(o) => !o && onDone(null)} title={`How ${s.model} picks its words`}
      text={<>Each setting you leave empty is {s.maker ? `${s.maker.who}'s` : "the runtime's"}, shown in grey. These are for the answers you read; Demido's own short questions to the model (which tool, which steps) keep theirs.</>}
      actions={<>
        {(Object.keys(s.yours.thinking).length > 0 || Object.keys(s.yours.plain).length > 0) && <Button variant="ghost" onClick={async () => onDone(await resetModelSettings(s.model))}>{s.maker ? `Use ${s.maker.who}'s again` : 'Use the runtime\'s again'}</Button>}
        <Button onClick={() => onDone(null)}>Cancel</Button>
        <Button variant="primary" disabled={bad || saving} onClick={() => void save()}>{saving ? 'Keeping them…' : 'Keep these'}</Button>
      </>}>
      <form className="mdl__sampling" onSubmit={(e) => { e.preventDefault(); void save() }} onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); void save() } }}>
        <span /><span className="d-type-caption d-text-secondary">When it thinks</span><span className="d-type-caption d-text-secondary">When it does not</span>
        {KNOBS.map((k) => (
          <div key={k.key} style={{ display: 'contents' }}>
            <span className="app-stack" style={{ gap: 'var(--d-space-2)' }}><span>{k.name}</span><span className="d-type-caption d-text-secondary">{k.hint}</span></span>
            {(['thinking', 'plain'] as const).map((which) => {
              const [typed, setTyped] = which === 'thinking' ? [thinking, setThinking] : [plain, setPlain]
              return <input key={which} className="d-input d-input--mono" inputMode="decimal" aria-label={`${k.name}, ${which === 'thinking' ? 'when it thinks' : 'when it does not'}`} placeholder={under(which, k.key)?.toString() ?? ''} value={typed[k.key]} onChange={(e) => setTyped({ ...typed, [k.key]: e.target.value })} />
            })}
          </div>
        ))}
      </form>
      {bad && <Signal level="caution">A setting is outside what it can be: temperature 0 to 2, top-p and min-p 0 to 1, top-k a whole number to 1000, the presence penalty −2 to 2, the repeat penalty 0.5 to 2.</Signal>}
    </Dialog>
  )
}

/** How a model picks its words, thinking and not, and who says so. */
function SamplingPart({ id }: { id: string }) {
  const [s, setS] = useState<ModelSettings | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [editing, setEditing] = useState(false)
  useEffect(() => {
    let alive = true
    setS(null)
    setError(null)
    readModelSettings(id).then((r) => { if (alive) setS(r) }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [id])
  if (error) return <Signal level="caution">The core did not say how this model is asked: {error}</Signal>
  if (!s) return null
  const maker = s.maker
  const said = maker
    ? <>{maker.how === 'card' ? `${maker.who} says so on its model card` : `${maker.who} put them in the model's generation_config.json`}{maker.read_on ? `, read on ${maker.read_on}` : ''}: <a href={maker.source} target="_blank" rel="noreferrer noopener">{maker.source.replace('https://', '')}</a>.{maker.found ? ` ${maker.found}` : ''}</>
    : <>Demido knows nothing its maker recommends{Object.keys(s.in_file).length ? '; the file carries settings of its own, which the runtime takes' : ", so the runtime's own settings apply"}.</>
  return (
    <div className="d-card"><div className="d-card__body app-stack">
      <div className="app-row">
        <span className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>
          <h3 className="d-card__title">How it picks its words</h3>
          <span className="d-type-caption d-text-secondary">{said}</span>
        </span>
        <Button size="sm" onClick={() => setEditing(true)}>Change…</Button>
      </div>
      <Facts rows={[
        ['When it thinks', <>{inWords(s.thinking.in_effect)} <span className="d-text-tertiary">({fromWords(s.thinking, maker?.who ?? null)})</span></>],
        ['When it does not', <>{inWords(s.plain.in_effect)} <span className="d-text-tertiary">({fromWords(s.plain, maker?.who ?? null)})</span></>],
      ]} />
      {editing && <SettingsDialog s={s} onDone={(now) => { setEditing(false); if (now) setS(now) }} />}
    </div></div>
  )
}

/** The two questions of a turn with tools, in each of the words a model can be asked in (DECISIONS L30). */
const ASK_WORDS: Record<string, string> = {
  whether: '“Does the request need a tool? Most do not.”',
  which: '“Which tool does the request need?”',
  can_you: '“Can you answer from what you know? If not, which tool?”',
}
const NEXT_WORDS: Record<string, string> = {
  whether: '“Is another tool needed? Mostly not.”',
  still: '“Does a part of the request still need a tool?”',
  before: '“Must something still be looked up or worked out first?”',
}
const scoreOf = (s: [number, number] | undefined) => (s ? `${s[0]} of ${s[1]}` : '—')

/** How a model on this computer uses tools: tried on it, the words chosen for it, and trying it (again). */
function ToolsPart({ m, canLoad }: { m: LocalModel; canLoad: boolean }) {
  const trying = useLocal((s) => s.trying[m.id])
  const t: Tried | null = m.tried
  const start = () => tryModel(m.id).catch((e: Error) => toast(e.message, undefined, 'task-failed'))
  const lead = trying
    ? `Trying it now: ${trying.of > 1 ? `${trying.done} of ${trying.of} short decisions` : 'starting'}. A minute or two; it stops if you ask it anything.`
    : t
      ? `Tried on ${new Date(t.tried_at).toLocaleDateString(undefined, { day: 'numeric', month: 'long' })}, in ${Math.max(1, Math.round(t.took_ms / 1000))} s. It is asked in the words it did best in.`
      : 'Not tried yet. Demido tries it on 26 short requests (a clock and a calculator; nothing is searched or sent), to ask it in the words it uses tools best in. It also happens by itself once it is downloaded, or after its first answer.'
  return (
    <div className="d-card"><div className="d-card__body app-stack">
      <div className="app-row">
        <span className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>
          <h3 className="d-card__title">How it uses tools</h3>
          <span className="d-type-caption d-text-secondary">{lead}</span>
        </span>
        {trying
          ? <Button size="sm" onClick={() => void stopTrying(m.id)}>Stop</Button>
          : <Button size="sm" disabled={!canLoad} onClick={() => void start()}>{t ? 'Try again' : 'Try it'}</Button>}
      </div>
      {(m.chooses || m.copies) && (
        <Facts rows={[
          ...(m.chooses ? [['Choosing a model for work', `${m.chooses.listed} and ${m.chooses.moved} of ${m.chooses.of}: ${m.chooses.listed * 18 >= 16 * m.chooses.of && m.chooses.moved * 18 >= 16 * m.chooses.of ? 'it may choose' : 'it may not choose'}`,
            'Eighteen pieces of work, the list of models in two orders (DECISIONS O19). It may choose a model for copying work with 16 or more right both ways; otherwise Demido’s rules decide for it.'] as [string, string, string]] : []),
          ...(m.copies ? [['Copying work', `${m.copies[0]} of ${m.copies[1]} right`, 'Ten tasks with known answers, on a fresh context: what decides whether a faster model may take copying work from a slower one (DECISIONS O22).'] as [string, string, string]] : []),
        ]} />
      )}
      {t && (
        <Facts rows={[
          ['Before a tool', <>{ASK_WORDS[t.ask] ?? t.ask} <span className="d-text-tertiary">· right {scoreOf(t.asks[t.ask])}</span></>,
            `Of the other words: ${Object.keys(ASK_WORDS).filter((k) => k !== t.ask).map((k) => `${ASK_WORDS[k]} ${scoreOf(t.asks[k])}`).join('; ')}.`],
          ['After a result', <>{NEXT_WORDS[t.ask_next] ?? t.ask_next} <span className="d-text-tertiary">· right {scoreOf(t.asks_next[t.ask_next])}</span></>,
            `Whether a second tool is needed, as when the time must then be worked out. Of the other words: ${Object.keys(NEXT_WORDS).filter((k) => k !== t.ask_next).map((k) => `${NEXT_WORDS[k]} ${scoreOf(t.asks_next[k])}`).join('; ')}.`],
        ]} />
      )}
    </div></div>
  )
}

/** The pictures of the sight trial, by the name the core gives each (L37). */
const SIGHT_PICTURES: Record<string, string> = { receipt: 'a receipt', bars: 'a bar chart', error: 'an error message', sign: 'a street sign', table: 'a table', code: 'some code' }
const shortRepo = (repo: string) => repo.split('/').pop() ?? repo

/** Whether a model sees (DECISIONS L37): for one that does, how it did at describing six drawn pictures; for one that
    cannot, the vision part made for the model it came from, offered once with its size, lent and tried; and who
    describes a picture for it meanwhile. */
function SightPart({ m, canLoad }: { m: LocalModel; canLoad: boolean }) {
  const changed = useSight((s) => s.changed)
  const lending = useSight((s) => s.lending[m.id])
  const trying = useSight((s) => Boolean(s.trying[m.id]))
  const downloads = useDownloads((s) => s.list)
  const [st, setSt] = useState<SightState | null>(null)
  const [seers, setSeers] = useState<Seers | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [asking, setAsking] = useState(false)
  const [sure, setSure] = useState(false)
  const read = (fresh = false) => {
    setAsking(fresh)
    return readSight(m.id, fresh).then((r) => { setSt(r); setError(null) }, (e: Error) => setError(e.message)).finally(() => setAsking(false))
  }
  useEffect(() => {
    let alive = true
    setSt(null)
    setSeers(null)
    setSure(false)
    readSight(m.id).then((r) => { if (alive) { setSt(r); setError(null) } }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [m.id])
  // Read again when the core says its sight changed (a part lent, taken away, a trial done).
  useEffect(() => { if (changed) void read() }, [changed]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (st && !st.sees) readSeers(m.id).then(setSeers, () => setSeers(null))
  }, [st, m.id])
  const title = <h3 className="d-card__title">Sight</h3>
  if (error) return <div className="d-card"><div className="d-card__body app-stack">{title}<Signal level="caution">The core did not say whether {m.id} sees: {error}</Signal></div></div>
  if (!st) return null
  const l = lending ?? st.lending
  const going = l && (l.state === 'downloading' || l.state === 'trying')
  const score = st.sight ?? m.sight ?? null
  const download = l?.download ? downloads.find((d) => d.id === l.download) : undefined
  const part = st.found?.part
  const describer = seers?.chosen ?? seers?.seers[0]?.id ?? null
  const describedBy = describer
    ? <>A picture given to it is described by <strong>{describer}</strong>{seers?.chosen ? ' (your choice, in Settings)' : ', the best model here that sees'}, and it is given its words.</>
    : <>No model on this computer sees, so a picture given to it is only said to be there. A session offers to download one that does.</>

  if (st.sees) {
    const lead = st.lent
      ? `It sees with ${shortRepo(st.lent.base)}'s vision part, which Demido lent it from ${st.lent.repo}${st.lent.lent_at ? ` on ${new Date(st.lent.lent_at).toLocaleDateString(undefined, { day: 'numeric', month: 'long' })}` : ''}.`
      : 'It sees: it came with a vision part, so it reads the pictures given to it.'
    return (
      <div className="d-card"><div className="d-card__body app-stack">
        <div className="app-row">
          <span className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>{title}<span className="d-type-caption d-text-secondary">{lead}</span></span>
          <Tip label="Six drawn pictures whose facts are known: a few seconds on the card"><Button size="sm" disabled={!canLoad || trying} onClick={() => void trySight(m.id)}>{trying ? 'Trying…' : score ? 'Try again' : 'Try it'}</Button></Tip>
          {st.lent && <Button size="sm" variant="ghost" disabled={trying} onClick={() => setSure(true)}>Take it away…</Button>}
        </div>
        {sure && (
          <Signal level="warning" actions={<><Button size="sm" onClick={() => setSure(false)}>Keep it</Button><Button size="sm" variant="danger" onClick={() => { setSure(false); void takeSightAway(m.id) }}>Take it away</Button></>}>
            The vision part's file{st.lent ? ` (${size(st.lent.size)})` : ''} is deleted{m.state === 'loaded' ? ', after the model is unloaded' : ''}, and {m.id} is as it was: it cannot see. A picture given to it is then described by a model that sees.
          </Signal>
        )}
        <Facts rows={[
          ['Vision part', st.vision_part ?? 'in its file'],
          ['Describing pictures', score ? `${score[0]} of ${score[1]} right` : trying ? 'being tried' : 'not tried yet',
            `Demido has it describe ${Object.values(SIGHT_PICTURES).join(', ')}, and checks each description for the facts in it. What chooses the model that describes pictures for models that cannot see.${!score ? ' It is also tried by itself after it first describes one.' : ''}`],
        ]} />
        {l?.state === 'done' && l.trial && <span className="d-type-caption d-text-secondary"><Glyph name="task-done" /> Lent and tried: {l.trial.right} of {l.trial.of} pictures described rightly ({l.trial.seen.map((x) => SIGHT_PICTURES[x] ?? x).join(', ')}).</span>}
      </div></div>
    )
  }

  const said = st.found?.base
    ? <>It was made from <span className="d-mono">{st.found.base}</span>{st.found.base_by ? ` (${st.found.base_by})` : ''}.</>
    : <>Neither its file nor Hugging Face names a model it was made from.</>
  return (
    <div className="d-card"><div className="d-card__body app-stack">
      <div className="app-row">
        <span className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>{title}<span className="d-type-caption d-text-secondary">It cannot see: it was published without a vision part. {said}</span></span>
        {!going && <Tip label="Ask Hugging Face again, not what was found this week"><Button size="sm" variant="ghost" disabled={asking} onClick={() => void read(true)}>{asking ? 'Asking…' : 'Look again'}</Button></Tip>}
      </div>
      {going && (
        <span className="d-type-caption d-text-secondary"><Glyph name="task-running" busy /> {l.state === 'trying'
          ? `Downloaded and given to ${m.id}; trying it on six pictures. If ${m.id} does not see with it, it is taken away again.`
          : `Downloading the vision part${download && download.total ? `: ${size(download.done)} of ${size(download.total)} (${Math.round((download.done / download.total) * 100)}%)` : ''}. It is among the downloads.`}</span>
      )}
      {!going && st.offer && part && (
        <div className="app-stack" style={{ gap: 'var(--d-space-8)' }}>
          <span>{m.id} can see with the vision part made for <span className="d-mono">{shortRepo(part.base)}</span>, the model it was made from: <span className="d-mono">{part.file.path}</span> from {part.repo}, {size(part.file.size)}. Demido downloads it, gives it to {m.id}, and tries it on six drawn pictures; if {m.id} does not see with it, it is taken away again.</span>
          <span className="app-row" style={{ gap: 'var(--d-space-8)' }}>
            <span className="app-spacer" />
            <Tip label="It is not offered again; a picture given to it is described by a model that sees"><Button size="sm" onClick={() => void declineSight(m.id)}>Not now</Button></Tip>
            <Button size="sm" variant="primary" onClick={() => void lendSight(m.id)}>Lend it · {size(part.file.size)}</Button>
          </span>
        </div>
      )}
      {!going && l?.state === 'failed' && <Signal level="caution">{l.problem}</Signal>}
      {!going && !l && st.found?.failed && <Signal level="caution">It was lent a vision part before: {st.found.failed}</Signal>}
      {!going && st.found?.declined && part && !st.found.failed && (
        <span className="app-row" style={{ gap: 'var(--d-space-8)' }}>
          <span className="d-type-caption d-text-secondary" style={{ flex: 1 }}>You said no to {shortRepo(part.base)}'s vision part ({size(part.file.size)}): it is not offered again.</span>
          <Button size="sm" variant="ghost" onClick={() => void lendSight(m.id)}>Lend it after all</Button>
        </span>
      )}
      {!going && st.found?.base && !part && <span className="d-type-caption d-text-secondary">No vision part made for that model was found on Hugging Face.</span>}
      <span className="d-type-caption d-text-secondary">{describedBy}</span>
    </div></div>
  )
}

/** The card's memory a person can give the experts used most, in MiB, besides fitting it as the model loads. */
const CACHES = [1024, 2048, 3072, 4096, 6144, 8192]

/** How a model made of experts is run (DECISIONS K37): all of it on the graphics card, or its experts in the
    computer's memory with those used most cached on the card. Demido decides unless the person does. */
function SetupPart({ m }: { m: LocalModel }) {
  const st = m.setup
  if (st.experts === null) return <DenseSetupPart m={m} />
  const way = st.chosen
  // A figure of the person's own stays theirs when they change how it runs; all on the card has no cache.
  const choose = (w: Way) => void setSetup(m.id, w, w === 'card' ? null : st.own_cache ? st.cache_mib : null)
  const figures = st.own_cache && st.cache_mib !== null && !CACHES.includes(st.cache_mib) ? [...CACHES, st.cache_mib].sort((a, b) => a - b) : CACHES
  const bigger = st.experts_mb !== null && st.memory_mb > 0 && st.experts_mb > st.memory_mb
  const loaded = m.state !== 'unloaded'
  const cache = st.cache_mib === null ? 'fitted to what is free on the card as it loads' : st.cache_mib === 0 ? (loaded ? 'none, as it is loaded' : 'none') : `${gb(st.cache_mib)}${loaded ? ', as it is loaded' : st.own_cache ? ', your figure' : ''}`
  return (
    <div className="d-card"><div className="d-card__body app-stack">
      <span className="app-stack" style={{ gap: 'var(--d-space-2)' }}>
        <h3 className="d-card__title">How it runs</h3>
        <span className="d-type-caption d-text-secondary">
          It is made of {st.experts} experts and uses a few of them for each word, so they can stay in the computer's memory while the rest of it is on the graphics card, with the experts used most kept on the card in the room left. Slower than all of it on the card, but a model far larger than the card runs.
        </span>
      </span>
      <Segmented<Way> label={`How ${m.id} runs`} value={way} onChange={choose} options={[{ value: 'auto', label: 'Demido decides' }, { value: 'card', label: 'All on the card' }, { value: 'experts', label: 'Experts in memory' }]} />
      <span className="d-type-caption d-text-secondary"><Glyph name={st.experts_in_memory ? 'task-done' : 'model-loaded'} /> {st.experts_in_memory ? 'Its experts are kept in the computer\'s memory.' : 'All of it goes on the graphics card.'} {st.why}</span>
      {st.experts_in_memory && (
        <Facts rows={[
          ['In the computer\'s memory', st.experts_mb !== null ? gb(st.experts_mb) : 'not measured yet', bigger ? `More than this computer's ${gb(st.memory_mb)}: what does not fit is read from the disk as it is used, which is slower. Close other large programs while it runs.` : st.experts_mb === null ? 'Measured the first time the runtime looks at it this way.' : undefined],
          ['Experts cached on the card', <span className="app-row" style={{ gap: 'var(--d-space-8)', flexWrap: 'wrap' }}>
            <Select label={`The card's memory for ${m.id}'s experts`} value={st.own_cache && st.cache_mib !== null ? String(st.cache_mib) : 'auto'} onChange={(v) => void setSetup(m.id, way === 'auto' ? 'experts' : way, v === 'auto' ? null : Number(v))}
              options={[{ value: 'auto', label: st.own_cache || st.cache_mib === null ? 'Fitted as it loads' : `${gb(st.cache_mib)}, fitted as it loaded` }, ...figures.map((c) => ({ value: String(c), label: `${gb(c)}, your figure` }))]} />
            <span className="d-type-caption d-text-tertiary">Now: {cache}. Fitted, it takes what is free on the card when it loads, less the memory kept free; more cached is faster.</span>
          </span>],
          ['Also', 'One answer at a time, its context in 8-bit numbers with flash attention, and every processor core at work.'],
        ]} />
      )}
    </div></div>
  )
}

/** How a dense model larger than the card is run (DECISIONS K41): every layer on the card, the feed-forward weights of
    its first layers in the computer's memory. Shown when it runs so, or the person chose how it runs; a model that fits
    runs all on the card and needs no choice. */
function DenseSetupPart({ m }: { m: LocalModel }) {
  const st = m.setup
  if (st.layers === null || (st.chosen === 'auto' && !st.ffn_in_memory)) return null
  const loaded = m.state !== 'unloaded'
  const held = st.ffn_layers === null ? 'How many layers\' is worked out from what is free on the card as it loads.' : `The feed-forward weights of the first ${st.ffn_layers} of its ${st.layers} layers${loaded ? ', as it is loaded' : ''}.`
  return (
    <div className="d-card"><div className="d-card__body app-stack">
      <span className="app-stack" style={{ gap: 'var(--d-space-2)' }}>
        <h3 className="d-card__title">How it runs</h3>
        <span className="d-type-caption d-text-secondary">
          It uses all of its weights for each word. Larger than the graphics card, every layer stays on the card with all of its context, and the larger part of the first layers, their feed-forward weights, stays in the computer's memory. Slower than all of it on the card, but a model larger than the card runs, and keeps its speed as a conversation grows.
        </span>
      </span>
      <Segmented<Way> label={`How ${m.id} runs`} value={st.chosen === 'experts' ? 'auto' : st.chosen} onChange={(w) => void setSetup(m.id, w, null)} options={[{ value: 'auto', label: 'Demido decides' }, { value: 'card', label: 'All on the card' }, { value: 'ffn', label: 'Part in memory' }]} />
      <span className="d-type-caption d-text-secondary"><Glyph name={st.ffn_in_memory ? 'task-done' : 'model-loaded'} /> {st.ffn_in_memory ? 'Part of each of its first layers is kept in the computer\'s memory.' : 'All of it goes on the graphics card, as far as it fits.'} {st.why}</span>
      {st.ffn_in_memory && (
        <Facts rows={[
          ['In the computer\'s memory', held, 'As few as leave the rest fitting on the card: fewer is faster.'],
          ['Also', 'Its context in 8-bit numbers with flash attention, and every processor core at work.'],
        ]} />
      )}
    </div></div>
  )
}

export function LocalDetail({ id }: { id: string | null }) {
  const list = useLocal((s) => s.list)
  const readAt = useLocal((s) => s.readAt)
  const error = useLocal((s) => s.error)
  const waiting = useLocal((s) => s.waiting)
  const progress = useLocal((s) => s.progress)
  const now = useNow(5000)
  const [sure, setSure] = useState<string | null>(null)
  if (error && !list) return <Page narrow title="On this computer"><Signal level="caution">The core could not list the models: {error}</Signal></Page>
  if (!list) return <Page narrow title="On this computer"><p className="d-text-secondary"><Glyph name="task-running" /> Looking in the models folder…</p></Page>
  const e = list.engine
  const m = list.models.find((x) => x.id === id) ?? list.models[0]
  const idleRule = e.idle_unload_min === null ? 'stays loaded' : `unloaded after ${e.idle_unload_min} min`
  return (
    <Page narrow title={m ? m.id : 'On this computer'} lead="Loading puts it on the graphics card; unloading frees the memory." about="A model in Demido's folder on this computer. Unloading ends its process.">
      {!e.runtime && <Signal level="caution" actions={<Button size="sm" onClick={() => open('/setup')}>Setup</Button>}>No model runtime is installed, so nothing can be loaded. Setup installs the one that suits this computer.</Signal>}
      {!m && list.models.length === 0 && <Empty icon={Box} title="No model on this computer yet" text={<>Pick one in Discover, or put a GGUF file in <span className="d-mono">{list.folder}</span> and it appears here.</>} action={<Button onClick={() => open('/setup')}>Get one chosen for this computer</Button>} />}
      {m && (() => {
        const s = stateOf(m, waiting[m.id])
        const left = unloadsIn(m, readAt, now)
        const busy = Boolean(waiting[m.id]) || m.state === 'loading'
        const far = progress[m.id]
        return (
          <div className="d-card"><div className="d-card__body app-stack">
            <div className="app-row">
              <span className="d-badge" data-tone={s.live ? 'success' : undefined}><Glyph name={s.glyph} tone={s.live ? 'live' : undefined} busy={s.glyph === 'model-loading'} />{s.words}{waiting[m.id] === 'loading' && far > 0 && far < 1 ? ` · ${Math.round(far * 100)}%` : ''}</span>
              {m.state === 'loaded' && left !== null && <span className="d-type-caption d-text-tertiary">Unused, it is unloaded in {wait(left)}.</span>}
              <span className="app-spacer" />
              {m.state === 'loaded'
                ? <Button disabled={busy} onClick={() => unloadLocal(m.id)}>Unload</Button>
                : <Button variant="primary" disabled={busy || !e.runtime} onClick={() => loadLocal(m.id)}>{busy ? 'Loading…' : 'Load'}</Button>}
              <Button variant="ghost" disabled={busy} onClick={() => setSure(m.id)}>Delete…</Button>
            </div>
            {sure === m.id && (
              <Signal level="warning" actions={<><Button size="sm" onClick={() => setSure(null)}>Keep it</Button><Button size="sm" variant="danger" onClick={() => { setSure(null); void deleteLocal(m.id) }}>Delete {size(m.size)}</Button></>}>
                {m.file} is deleted from the models folder{m.state === 'loaded' ? ', after it is unloaded' : ''}. It cannot be undone; a model from Hugging Face can be downloaded again. Sessions that use it keep their messages, and need another model to go on.
              </Signal>
            )}
            <Facts rows={[
              ['File', m.file],
              ['On disk', size(m.size)],
              ['On the graphics card', m.needs_mb !== null ? `${gb(m.needs_mb)} · ${m.context.toLocaleString()} tokens` : 'not measured yet', m.needs_mb !== null ? 'As the runtime measured it, at that context.' : 'Measured the first time the runtime looks at it.'],
              ['Loads in', m.loads_in_ms !== null ? `${(m.loads_in_ms / 1000).toFixed(1)} s` : 'not loaded yet', m.loads_in_ms !== null ? 'The last time it was loaded.' : undefined],
              ['Writes', m.tokens_per_second !== null ? `${Math.round(m.tokens_per_second)} tokens/s` : 'not yet', 'On this computer, from its real answers.'],
              ['Thinking', m.thinking === null ? 'not known yet' : !m.thinking.length ? 'no' : m.thinking.length === 1 && m.thinking[0] === 'on' ? 'on or off' : m.thinking.join(', '), m.thinking?.length ? 'Whether it thinks first is set in each session.' : m.thinking === null ? 'Known once it has been loaded.' : undefined],
              ['Takes in', m.takes === null ? 'not known yet' : ['text', ...m.takes].join(', ')],
              ['Can hold in mind', m.context_length !== null ? `${m.context_length.toLocaleString()} tokens` : 'not known yet', m.context_length !== null ? 'As it says itself.' : 'Known once the runtime has looked at it.'],
              ['Loaded with room for', <span className="app-row" style={{ gap: 'var(--d-space-8)', flexWrap: 'wrap' }}>
                <Select label={`What ${m.id} is loaded with room for`} value={m.own_context ? String(m.context) : 'default'} onChange={(v) => void setContext(m.id, v === 'default' ? null : Number(v))}
                  options={[{ value: 'default', label: e.automatic ? (m.own_context ? 'Worked out for it (Automatic, Settings)' : `${m.context.toLocaleString()} tokens, worked out for it (Automatic, Settings)`) : `${e.context.toLocaleString()} tokens, as every model (Settings)` },
                    ...[2048, 4096, 8192, 16384, 32768, 65536, 131072].filter((c) => m.context_length === null || c <= m.context_length).filter((c) => m.own_context || c !== (e.automatic ? m.context : e.context)).map((c) => ({ value: String(c), label: `${c.toLocaleString()} tokens, its own` }))]} />
                <span className="d-type-caption d-text-tertiary">More holds a longer conversation and needs more memory. {e.automatic && !m.own_context ? 'Worked out from what it takes on your graphics card, once it has been loaded; a new figure is used when the runtime next starts. ' : ''}Changing it starts the runtime again, unless an answer is being written.</span>
              </span>],
            ]} />
          </div></div>
        )
      })()}
      {m && <SetupPart m={m} />}
      {m && <SightPart m={m} canLoad={Boolean(e.runtime)} />}
      {m && <ToolsPart m={m} canLoad={Boolean(e.runtime)} />}
      {m && <SamplingPart id={m.id} />}
      <div>
        <p className="d-list__label" style={{ paddingInline: 0 }}>How models are run here</p>
        <Facts rows={[
          ['Runtime', e.runtime ? `${e.runtime} · ${e.running ? 'running' : 'stopped'}` : 'none installed', e.runtime && !e.running ? 'It starts when a model is loaded.' : undefined],
          ['Context', e.automatic ? 'Worked out for each model' : `${e.context.toLocaleString()} tokens`, e.automatic ? `From what each takes on the graphics card, up to 32k; ${e.context.toLocaleString()} tokens until a model has been loaded once. Settings › Models and memory.` : 'For every model: Settings › Models and memory.'],
          ['Memory kept free', gb(e.margin_mb), 'Of graphics memory. When a model would not fit beside what is loaded, the one used longest ago is unloaded first.'],
          ['When idle', idleRule, e.idle_unload_min === null ? 'A loaded model stays loaded until you unload it.' : `A loaded model that is not used for ${e.idle_unload_min} min is unloaded.`],
          ['Folder', list.folder],
        ]} />
      </div>
    </Page>
  )
}
