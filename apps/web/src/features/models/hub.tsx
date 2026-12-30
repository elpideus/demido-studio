/* Models on Hugging Face or ModelScope that the runtime runs (GGUF), searched through the core: whether each fits this computer, the sizes
   it comes in, what its maker says of it, and downloading one into the models folder. */
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { AudioLines, Boxes, Brain, Check, Copy, Download as DownloadIcon, ExternalLink, Eye, KeyRound, Wrench } from 'lucide-react'
import { hubModel, pauseDownload, PLACES, readToken, removeToken, resumeDownload, saveToken, searchHub, startDownload, stopDownload, useDownloads, type Download, type HubDetail, type HubModel, type HubPlace, type HubQuant, type Search, type TokenFacts } from '@/data/hub'
import { nameOf } from '@/data/model-names'
import { openOutside } from '@/data/outside'
import { About, Button, Dialog, Icon, Section, Signal, Skeleton, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { count, dayMonth, plural, shortCount, shortSize } from '@/ui/format'
import { Face, Fact, FactList, Fold, List, Row } from '@/ui/list'
import { Prose } from '@/ui/prose'
import { Main } from '@/ui/screen'
import { Bar, CanDo } from './parts'
import { FIT, fitOf, fitWhy, gb, numbers, numbersShort, repoName, tokens } from './words'

/* ───────── searching ───────── */

export interface Found { models: HubModel[] | null; next: string | null; error: string | null; busy: boolean; more: () => void; again: () => void }
/** A search, a page at a time. `on`: false while nobody looks at it, and then nothing is asked. */
export function useHubSearch(search: Search, on: boolean): Found {
  const key = JSON.stringify(search)
  const [at, setAt] = useState<{ key: string; models: HubModel[] | null; next: string | null; error: string | null }>({ key: '', models: null, next: null, error: null })
  const [busy, setBusy] = useState(false)
  const [turn, setTurn] = useState(0)
  const now = useRef(key)
  now.current = key
  const read = useRef('')
  useEffect(() => {
    if (!on || read.current === `${key} ${turn}`) return
    let gone = false
    // Typing is waited out: one question for a word, not one for each letter.
    const soon = setTimeout(() => {
      searchHub(search).then((page) => { if (!gone) { read.current = `${key} ${turn}`; setAt({ key, models: page.models, next: page.next, error: null }) } }, (e: Error) => { if (!gone) setAt({ key, models: null, next: null, error: e.message }) })
    }, search.q.trim() ? 400 : 0)
    return () => { gone = true; clearTimeout(soon) }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, on, turn])
  const more = () => {
    if (!at.next || busy) return
    setBusy(true)
    searchHub(search, at.next).then((page) => { if (now.current === key) setAt((was) => ({ ...was, models: [...(was.models ?? []), ...page.models.filter((m) => !was.models?.some((x) => x.id === m.id))], next: page.next })) }, (e: Error) => { if (now.current === key) setAt((was) => ({ ...was, error: e.message })) }).finally(() => setBusy(false))
  }
  const mine = at.key === key
  return { models: mine ? at.models : null, next: mine ? at.next : null, error: mine ? at.error : null, busy, more, again: () => { setAt((was) => ({ ...was, key: '' })); setTurn((n) => n + 1) } }
}

const page = (place: HubPlace, repo: string) => (place === 'modelscope' ? `https://modelscope.cn/models/${repo}` : `https://huggingface.co/${repo}`)
export function HubRow({ m, place, current, fits, onOpen }: { m: HubModel; place: HubPlace; current: boolean; /** Whether it fits is said: not where only those that do are listed. */ fits: boolean; onOpen: () => void }) {
  const said = m.gated ? 'Asks for terms' : fits && m.fits ? FIT[m.fits] : null
  return (
    <Row name={repoName(m.id)} current={current} quiet={m.fits === 'no'} onSelect={onOpen} lead={<Face size="sm" name={m.author} seed={m.author} />} title={<span title={m.id}>{repoName(m.id)}</span>}
      sub={[m.measured && m.measured.of > 0 ? `tools ${m.measured.right} of ${m.measured.of} here` : null, m.author, m.params !== null ? numbersShort(m.params) : null, `${shortCount(m.downloads)} downloads`].filter(Boolean).join(' · ')}
      end={m.usual_size ? `~${shortSize(m.usual_size)}` : undefined} badge={said ? <span className="d-row__meta">{said}</span> : undefined}
      menu={[
        { label: `Open its page on ${PLACES[place]}`, lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => openOutside(page(place, m.id)) },
        { label: 'Copy the name', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(m.id) },
      ]} />
  )
}

/* ───────── one of them ───────── */

export interface Hub { detail: HubDetail | null; error: string | null; again: () => void; token: TokenFacts | null | undefined; setToken: (t: TokenFacts | null) => void }
/** A model's page, read when it is opened, and again once a download of it is done: that changes what is on the disk. */
export function useHubModel(repo: string | null, place: HubPlace): Hub {
  const [at, setAt] = useState<{ repo: string; place: HubPlace; detail: HubDetail | null; error: string | null } | null>(null)
  const [token, setToken] = useState<TokenFacts | null | undefined>(undefined)
  const [turn, setTurn] = useState(0)
  const done = useDownloads((s) => s.list.filter((d) => d.repo === repo && d.place === place && d.state === 'done').length)
  useEffect(() => {
    if (!repo) return
    let gone = false
    hubModel(repo, place).then((detail) => { if (!gone) setAt({ repo, place, detail, error: null }) }, (e: Error) => { if (!gone) setAt((was) => ({ repo, place, detail: was?.repo === repo && was.place === place ? was.detail : null, error: e.message })) })
    return () => { gone = true }
  }, [repo, place, done, turn])
  // Only Hugging Face takes a token of the person's.
  const gated = place === 'huggingface' && Boolean(at?.detail?.model.gated)
  useEffect(() => { if (gated && token === undefined) readToken().then(setToken, () => setToken(null)) }, [gated, token])
  const mine = at && at.repo === repo && at.place === place ? at : null
  return { detail: mine?.detail ?? null, error: mine?.error ?? null, again: () => { setAt(null); setTurn((n) => n + 1) }, token, setToken }
}

/** Giving Demido a Hugging Face token, for models whose makers ask for their terms to be accepted. */
function TokenDialog({ onDone }: { onDone: (facts: TokenFacts | null) => void }) {
  const [value, setValue] = useState('')
  const [saving, setSaving] = useState(false)
  const save = async () => {
    if (!value.trim() || saving) return
    setSaving(true)
    const facts = await saveToken(value.trim())
    setSaving(false)
    if (facts) onDone(facts)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onDone(null)} title="Add your Hugging Face token"
      text="For models whose makers ask you to accept their terms first: Hugging Face then lets your account download them. Demido sends the token only to Hugging Face, with the requests for such a model’s files, and shows only its last four characters again."
      actions={<><Button onClick={() => onDone(null)}>Cancel</Button><Button variant="primary" disabled={!value.trim() || saving} onClick={() => void save()}>{saving ? 'Keeping it…' : 'Keep the token'}</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); void save() }}>
        <label className="d-field">
          <span className="d-field__label">Token</span>
          <input className="d-input d-input--mono" type="password" autoComplete="off" spellCheck={false} autoFocus placeholder="hf_…" value={value} onChange={(e) => setValue(e.target.value)} />
          <span className="d-field__help">Make one at <a href="https://huggingface.co/settings/tokens" target="_blank" rel="noreferrer noopener">huggingface.co/settings/tokens</a>: one that may only read is enough.</span>
        </label>
      </form>
    </Dialog>
  )
}

/** Under way: it comes, or waits its turn. */
const under = (d: Download) => d.state === 'waiting' || d.state === 'downloading'
export const unfinished = (d: Download) => d.state !== 'done'
const partOf = (d: Download) => (d.done * 100) / Math.max(1, d.total)

/** One size it comes in: how large, how it would stand here, and getting it. */
function SizeRow({ q, detail, may, going, onOpen }: { q: HubQuant; detail: HubDetail; may: boolean; going?: Download; onOpen: (id: string) => void }) {
  const file = q.files[0]?.path.split('/').at(-1)
  return (
    <li className="mdl-size" data-fits={q.fits}>
      <span className="mdl-size__name"><b title={q.name}>{q.name}</b>{q.recommended && <span className="d-badge">Best here</span>}</span>
      <span className="mdl-size__much">{shortSize(q.size)}</span>
      <span className="mdl-size__fit">{going ? <Bar part={partOf(going)} label={`Downloading ${q.name}`} /> : <span>{fitOf(q, detail.machine)}</span>}
        <About label={`More about ${q.name}`}>
          <p>{fitWhy(q.fits, detail.machine)}</p>
          <p>It needs about {gb(q.needs_mb)} with room for {tokens(detail.machine.context)}. That is worked out from its size; the runtime measures it once it is loaded.</p>
          <p>{q.files.length > 1 ? `${q.files.length} files` : file}, kept in the models folder{q.files.length > 1 || detail.vision_part ? ` as ${q.local_id}` : ''}.</p>
        </About>
      </span>
      <span className="mdl-size__do">
        {going ? <><span className="mdl-value">{going.state === 'waiting' ? 'Waits its turn' : `${Math.floor(partOf(going))}%`}</span><Button size="sm" variant="ghost" onClick={() => void pauseDownload(going.id)}>Pause</Button></>
          : q.on_disk ? <Button size="sm" variant="ghost" onClick={() => onOpen(q.local_id)}><Icon icon={Check} size="sm" />On this computer</Button>
            : <Button size="sm" disabled={!may} onClick={() => void startDownload(detail.model.id, q.name, undefined, detail.place)}><Icon icon={DownloadIcon} size="sm" />Download</Button>}
      </span>
    </li>
  )
}

export function HubMain({ repo, place, hub, onOpen }: { repo: string; place: HubPlace; hub: Hub; onOpen: (id: string) => void }) {
  const { detail, error, token, setToken } = hub
  const [asking, setAsking] = useState(false)
  const all = useDownloads((s) => s.list)
  const downloads = useMemo(() => all.filter((d) => d.repo === repo && d.place === place), [all, repo, place])
  const going = downloads.filter(under)
  const last = downloads.at(-1)
  const ended = last && (last.state === 'failed' || last.state === 'paused') ? last : null
  const m = detail?.model
  const best = detail?.quants.find((q) => q.recommended) ?? detail?.quants[0]
  // ModelScope lets nobody have a gated model without an account there, which Demido does not use.
  const may = Boolean(m && (!m.gated || (place === 'huggingface' && token)))
  const menu: MenuEntry[] = [
    { label: `Open its page on ${PLACES[place]}`, lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => openOutside(detail?.page ?? page(place, repo)) },
    { label: 'Copy the name', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(repo) },
    ...(m?.gated && place === 'huggingface' ? [{ kind: 'sep' } as MenuEntry, token
      ? { label: 'Delete the token', hint: `…${token.ends_with}`, lead: <Icon icon={KeyRound} size="sm" />, danger: true, onSelect: async () => { if (await removeToken()) setToken(null) } }
      : { label: 'Add your token…', lead: <Icon icon={KeyRound} size="sm" />, onSelect: () => setAsking(true) }] : []),
  ]
  const frame = (inside: ReactNode, actions?: ReactNode) => (
    <Main title={repoName(repo)} menu={menu} sub={[repo.split('/')[0], m?.licence].filter(Boolean).join(' · ')} actions={actions}><div className="app-page"><div className="app-page__inner mdl-page">{inside}</div></div></Main>
  )
  if (error && !detail) return frame(<Signal level="caution" actions={<Button size="sm" onClick={hub.again}>Try again</Button>}>{PLACES[place]} did not show it. {error}</Signal>)
  if (!detail || !m) return frame(<Skeleton rows={6} />)
  const can = (what: string) => [...m.takes, ...m.does].includes(what)
  return frame(
    <>
      {ended && going.length === 0 && (
        <Signal level="caution" actions={<>
          {may && <Button size="sm" onClick={() => void resumeDownload(ended.id)}>{ended.state === 'paused' ? 'Go on' : 'Try again'}</Button>}
          <Button variant="ghost" size="sm" onClick={() => void stopDownload(ended.id, true)}>Remove what was downloaded</Button>
        </>}>{ended.state === 'paused' ? `${ended.quant} is paused at ${Math.floor(partOf(ended))}%. It goes on from there.` : ended.problem ?? 'The download did not finish.'}</Signal>
      )}
      {m.gated && place !== 'huggingface' && <Signal level="note">Its maker asks for terms to be accepted with an account at {PLACES[place]}. Demido downloads only what is there for everybody.</Signal>}
      {m.gated && place === 'huggingface' && token !== undefined && (token
        ? <Signal level="note">Its maker asks for terms. Demido downloads it with your token (…{token.ends_with}), once you have accepted them <a href={detail.page} target="_blank" rel="noreferrer noopener">on its page</a> with the same account.</Signal>
        : <Signal level="caution" actions={<Button size="sm" onClick={() => setAsking(true)}>Add your token…</Button>}>Its maker asks you to accept its terms <a href={detail.page} target="_blank" rel="noreferrer noopener">on its page</a> first. Then add your Hugging Face token, and Demido downloads it with that.</Signal>)}
      <div className="app-cols">
        <div>
          <CanDo all={[
            { icon: Wrench, on: can('tools'), name: can('tools') ? 'Uses tools' : 'Tools', text: m.measured && m.measured.of > 0 ? `Right in ${m.measured.right} of ${m.measured.of} requests here` : can('tools') ? 'As its files say' : 'Its files do not say' },
            { icon: Brain, on: can('thinking'), name: can('thinking') ? 'Thinks first' : 'Thinking', text: can('thinking') ? 'As its files say' : 'Its files do not say' },
            { icon: Eye, on: can('images'), name: can('images') ? 'Sees' : 'Does not see', text: detail.vision_part ? `Its vision part comes with it, ${shortSize(detail.vision_part.size)}` : can('images') ? 'Reads the pictures you give it' : 'Another model can look for it' },
            { icon: AudioLines, on: can('sound'), name: can('sound') ? 'Hears' : 'Does not hear', text: can('sound') ? 'Takes sound as it is' : 'Voice writes down what you say' },
            ...(can('embedding') ? [{ icon: Boxes, on: true, name: 'For searching', text: 'It compares texts, and does not talk' }] : []),
          ]} />
          <Section title="Sizes" about={<><p>One model, packed to several sizes. A smaller one needs less memory and loses a little quality. The one marked is the best that fits on the graphics card with the memory kept free.</p><p>Only models in the form this runtime runs (GGUF files) are listed here.</p><p>Each file is checked against the sum {PLACES[place]} lists for it before it is used.</p>
            {detail.others.length > 0 && <p>Not offered: {plural(detail.others.length, 'more file')} that {detail.others.length === 1 ? 'is' : 'are'} not this model ({detail.others.map((f) => f.path).join(', ')}).</p>}</>}>
            {detail.quants.length ? <ul className="d-settings mdl-sizes">{detail.quants.map((q) => <SizeRow key={q.name} q={q} detail={detail} may={may} going={going.find((d) => d.quant === q.name)} onOpen={onOpen} />)}</ul>
              : <p className="d-text-secondary">It has no file Demido can run.</p>}
          </Section>
        </div>
        <div>
          <Section title="From its maker">
            {detail.card ? <div className="mdl-card"><Prose text={detail.card} /></div> : <p className="d-text-secondary">Its maker wrote nothing about it.</p>}
          </Section>
        </div>
      </div>
      {asking && <TokenDialog onDone={(facts) => { setAsking(false); if (facts) setToken(facts) }} />}
    </>,
    going.length > 0 || !best ? undefined
      : best.on_disk ? <Button size="sm" onClick={() => onOpen(best.local_id)}>Open</Button>
        : <Button size="sm" variant="primary" disabled={!may} onClick={() => void startDownload(repo, best.name, undefined, place)}><Icon icon={DownloadIcon} size="sm" />Download · {shortSize(best.size)}</Button>,
  )
}

export function HubDetails({ detail }: { detail: HubDetail }) {
  const { model: m, machine } = detail
  const best = detail.quants.find((q) => q.recommended)
  return (
    <>
      <Fold id="models.here" title="On this computer">
        <FactList>
          <Fact name="Best size here">{best ? best.name : 'none fits'}</Fact>
          {best && <Fact name="It needs">{`about ${gb(best.needs_mb)}`}</Fact>}
          <Fact name="Graphics card">{machine.card_mb > 0 ? gb(machine.card_mb) : 'none it can use'}</Fact>
          <Fact name="Kept free">{gb(machine.margin_mb)}</Fact>
        </FactList>
      </Fold>
      <Fold id="models.hub" title="Facts">
        <FactList>
          <Fact name="Maker">{m.author}</Fact>
          {m.params !== null && <Fact name="Parameters">{numbers(m.params)}</Fact>}
          {m.context_length !== null && <Fact name="Can hold">{tokens(m.context_length)}</Fact>}
          <Fact name="Licence">{m.licence ?? 'not given'}</Fact>
          {m.updated && <Fact name="Updated">{dayMonth(Date.parse(m.updated))}</Fact>}
          <Fact name="Downloads">{count(m.downloads)}</Fact>
          <Fact name="Likes">{count(m.likes)}</Fact>
          {m.architecture && <Fact name="Kind">{m.architecture}</Fact>}
          {/* ModelScope gives its files by a branch, whose name says nothing of which version it is. */}
          {detail.place !== 'modelscope' && <Fact name="Version" title={detail.revision}>{detail.revision.slice(0, 10)}</Fact>}
        </FactList>
        <List label="Elsewhere"><Row lead={<Icon icon={ExternalLink} />} title={`Open on ${PLACES[detail.place]}`} opens={false} onSelect={() => openOutside(detail.page)} /></List>
      </Fold>
    </>
  )
}

/** What a download is called: the model it is of, by its own name. */
export const downloadName = (d: Download) => nameOf(d.local_id).name
export { partOf, under }
