/* Model servers of the person's own (LM Studio, Ollama, llama.cpp's server, vLLM), as Providers shows them: the group in its
   list, the page of one, more about it, and the dialogs that add, change and remove one.

   Where a server runs is said wherever it is shown, by the address that is really used: on this computer, on the home
   network, or on the internet. A key is given once and never shown again. */
import { useEffect, useId, useRef, useState } from 'react'
import { Navigate, useNavigate } from 'react-router'
import { Copy, MessageSquarePlus, PenLine, Plus, RefreshCw, Server, SlidersHorizontal, Trash2 } from 'lucide-react'
import { addOwnServer, changeOwnModel, changeOwnServer, lookAtOwnServer, readOwnServers, removeOwnServer, useOwnServers, whereIs, type OwnAddress, type OwnKind, type OwnModel, type OwnSaid, type OwnServer, type RunsAt } from '@/data/own-servers'
import { holds } from '@/data/providers'
import { newSession } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { Button, ContextMenu, Dialog, Empty, Icon, Section, Segmented, Signal, Skeleton, Switch, Tip, Toggle, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { count, longTime, plural, shortTime } from '@/ui/format'
import { isSend } from '@/ui/keys'
import { Face, Fact, FactList, Find, Fold, Group, Row, Some } from '@/ui/list'
import { Main } from '@/ui/screen'
import './own-server.css'

const WHERE: Record<RunsAt, string> = { here: 'On this computer', home: 'On your home network', elsewhere: 'On the internet' }
const low = (s: string) => s.charAt(0).toLocaleLowerCase() + s.slice(1)
/** Where each program listens unless it is told otherwise. */
const USUAL: { name: string; address: string }[] = [
  { name: 'LM Studio', address: '127.0.0.1:1234' }, { name: 'Ollama', address: '127.0.0.1:11434' }, { name: 'llama.cpp', address: '127.0.0.1:8080' }, { name: 'vLLM', address: '127.0.0.1:8000' },
]
/** How one is told, in each program, to give a model more room. */
const MORE_ROOM: Partial<Record<OwnKind, string>> = {
  ollama: 'Start Ollama with OLLAMA_CONTEXT_LENGTH set higher (its app has “Context length” in its settings)',
  'lm-studio': 'In LM Studio, set a higher “Context Length” for the model and load it again',
  'llama-cpp': 'Start llama-server with a higher --ctx-size',
  vllm: 'Start vLLM with a higher --max-model-len',
}
const FIRST_MODEL: Partial<Record<OwnKind, string>> = {
  ollama: 'Get one in Ollama, for example with “ollama pull” and its name, then look again.',
  'lm-studio': 'Download one in LM Studio, then look again. With “Just-in-Time model loading” off, it lists only what is loaded.',
}

/** How a server stands, in the line under its name. */
export function ownStanding(s: OwnServer): string {
  switch (s.state) {
    case 'silent': return 'Does not answer'
    case 'refused': return s.key ? 'Does not accept its key' : 'Wants a key'
    case 'strange': return 'No model server is there now'
    case 'moved': return 'Leads somewhere else now'
    default: return `${s.models.length ? plural(s.models.length, 'model') : 'No model yet'} · ${low(WHERE[s.place])}`
  }
}
const wellNow = (s: OwnServer) => s.state === 'ready' || s.state === 'unknown'

/** Looks again, and says how it went where the page would not. */
async function look(s: OwnServer) {
  try {
    const now = await lookAtOwnServer(s.id)
    if (now.state === 'ready') toast(`${now.name} answers. It has ${now.models.length ? plural(now.models.length, 'model') : 'no model yet'}.`, undefined, 'task-done')
  } catch (e) {
    toast(`Not looked at. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/* ───────── in the list ───────── */

/** `at`: what is open in Providers, as its address has it: `own` or `own/<id>` for these. `only`: those a search found. */
export function OwnServersGroup({ at, only }: { at: string; only?: OwnServer[] }) {
  const go = useNavigate()
  const { servers: all, error } = useOwnServers()
  const servers = only ?? all
  const [doing, setDoing] = useState<Doing | null>(null)
  const add = () => setDoing({ what: 'add' })
  if (only && !only.length && !doing) return null
  return (
    <>
      <Group label="Your own servers" menu={[{ label: 'Add a server…', lead: <Icon icon={Plus} size="sm" />, onSelect: add }]}>
        {servers?.map((s) => (
          <Row key={s.id} name={s.name} title={s.name} lead={<Face size="sm" name={s.name} seed={s.id} />} sub={ownStanding(s)} quiet={!wellNow(s)} current={at === `own/${s.id}`} onSelect={() => go(`/providers/own/${s.id}`)} menu={menuOf(s, setDoing)} />
        ))}
        {!servers && !error && <Skeleton rows={1} lead />}
        {!only && (servers || error) && <Row name="Add a server" title="Add a server…" lead={<Icon icon={Plus} />} opens={false} current={at === 'own' && !servers?.length} onSelect={add} />}
      </Group>
      <Dialogs doing={doing} at={at} onClose={() => setDoing(null)} />
    </>
  )
}

type Doing = { what: 'add' } | { what: 'change' | 'remove'; server: OwnServer } | { what: 'model'; server: OwnServer; model: OwnModel }
const menuOf = (s: OwnServer, set: (d: Doing) => void): MenuEntry[] => [
  { label: 'Look again', hint: 'for its models', lead: <Icon icon={RefreshCw} size="sm" />, onSelect: () => void look(s) },
  { label: 'Change…', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => set({ what: 'change', server: s }) },
  { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(s.address) },
  { kind: 'sep' },
  { label: 'Remove…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => set({ what: 'remove', server: s }) },
]
function Dialogs({ doing, at, onClose }: { doing: Doing | null; at?: string; onClose: () => void }) {
  if (!doing) return null
  if (doing.what === 'remove') return <RemoveDialog s={doing.server} at={at} onClose={onClose} />
  if (doing.what === 'model') return <ModelDialog s={doing.server} m={doing.model} onClose={onClose} />
  return <ServerDialog s={doing.what === 'change' ? doing.server : undefined} onClose={onClose} />
}

/* ───────── the page of one ───────── */

/** `id` empty: none is asked for. */
export function OwnServerMain({ id }: { id: string }) {
  const { servers, error } = useOwnServers()
  const [doing, setDoing] = useState<Doing | null>(null)
  const [looking, setLooking] = useState(false)
  const s = servers?.find((x) => x.id === id)
  const again = async () => { if (!s || looking) return; setLooking(true); await look(s); setLooking(false) }
  const add = <Button variant="primary" onClick={() => setDoing({ what: 'add' })}><Icon icon={Plus} size="sm" />Add a server</Button>
  // None is asked for, and there are some: the first is shown, not the words for somebody who has none.
  if (!id && servers?.length) return <Navigate to={`/providers/own/${servers[0].id}`} replace />
  if (!s)
    return (
      <Main title="Your own servers">
        <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
          {error && !servers ? <Signal level="caution" actions={<Button size="sm" onClick={() => void readOwnServers()}>Try again</Button>}>Your servers could not be read. {error}</Signal>
            : !servers ? <Skeleton rows={4} />
              : id ? <Empty icon={Server} title="This server is not in Demido any more" text="It was removed. Sessions that used it keep what was said." action={add} />
                : <Empty icon={Server} title="Use the models you run yourself" text="LM Studio, Ollama, llama.cpp’s server or vLLM, on this computer or another one. Its models are then in every list of models, and cost nothing." action={add} />}
        </div></div>
        <Dialogs doing={doing} onClose={() => setDoing(null)} />
      </Main>
    )
  const little = s.models.filter((m) => m.facts.chosen && !m.said.context_length && m.facts.context_length && m.facts.context_length < 16_384 && (m.most_context ?? 0) > m.facts.context_length)
  const none = s.models.length > 0 && !s.models.some((m) => m.facts.chosen)
  return (
    <Main title={s.name} menu={menuOf(s, setDoing)} sub={`${s.kind_name} · ${low(WHERE[s.place])}`}
      actions={<>
        <Button size="sm" disabled={looking} onClick={() => void again()}><Icon icon={RefreshCw} size="sm" />{looking ? 'Looking…' : 'Look again'}</Button>
        <Button size="sm" onClick={() => setDoing({ what: 'change', server: s })}>Change…</Button>
      </>}>
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
        {s.problem && (
          <Signal level="caution" actions={s.state === 'moved' || s.state === 'refused' ? <Button size="sm" onClick={() => setDoing({ what: 'change', server: s })}>{s.state === 'refused' ? 'Give it a key…' : 'Look at its address…'}</Button> : undefined}>
            {s.problem}{s.looked_at ? ` Last answered: ${longTime(s.looked_at)}.` : ''}
          </Signal>
        )}
        {s.unencrypted && <Signal level="caution">This server is on the internet and its address is not encrypted: anyone on the way can read what you say to it{s.key ? ', and its key' : ''}. If it has an https address, use that one.</Signal>}
        {none && <Signal level="note">Sessions can use none of its models yet. Turn on those you want.</Signal>}
        {wellNow(s) && little.length > 0 && MORE_ROOM[s.kind] && (
          <Signal level="note">{little.length === 1 ? `${little[0].facts.name} is` : `${little.length} of its models are`} given little room here, so Demido makes long conversations shorter early. {MORE_ROOM[s.kind]}. More room needs more memory.</Signal>
        )}
        {s.models.length > 0
          ? <Section title="Models" about={<><p>Those turned on are in every list of models: sessions, schedules, characters.</p><p>{s.place === 'here' ? 'What you say to them stays on this computer' : s.place === 'home' ? 'What you say to them stays on your home network' : 'What you say to them is sent over the internet to this server'}{s.place !== 'elsewhere' && s.models.some((m) => m.facts.place === 'elsewhere') ? ', except where a model says otherwise' : ''}. They cost nothing in Demido.</p></>}>
              <Models s={s} onSay={(model) => setDoing({ what: 'model', server: s, model })} />
            </Section>
          : wellNow(s) && <Empty compact icon={Server} title="It has no model to talk with yet" text={FIRST_MODEL[s.kind] ?? 'Load one there, then look again.'} action={<Button disabled={looking} onClick={() => void again()}>Look again</Button>} />}
      </div></div>
      <Dialogs doing={doing} at={`own/${s.id}`} onClose={() => setDoing(null)} />
    </Main>
  )
}

const NOT_KNOWN: Record<string, string> = { context: 'how much it holds', images: 'whether it takes pictures', thinking: 'whether it thinks first' }
/** What is known of a model, in a line. */
function known(m: OwnModel): string {
  const f = m.facts, unknown = f.unknown ?? []
  return [
    f.context_length ? `holds ${holds(f.context_length)}${m.most_context && m.most_context > f.context_length ? ` of the ${holds(m.most_context)} it could` : ''}` : null,
    unknown.includes('thinking') ? null : !f.thinking.length ? 'does not think first' : f.always_thinks ? 'always thinks first' : 'can think first',
    f.takes.includes('images') ? 'takes pictures' : null,
  ].filter(Boolean).join(' · ')
}

function Models({ s, onSay }: { s: OwnServer; onSay: (m: OwnModel) => void }) {
  const go = useNavigate()
  const [find, setFind] = useState('')
  const start = async (id: string) => { const made = await newSession(id); if (made) go(`/sessions/${made}`) }
  const offer = (m: OwnModel, chosen: boolean) => void changeOwnModel(s.id, m.name, { chosen }).catch((e: Error) => toast(`Not changed. ${e.message}`, undefined, 'task-failed'))
  const words = find.toLocaleLowerCase().split(/\s+/).filter(Boolean)
  const shown = s.models.filter((m) => words.every((w) => `${m.facts.name} ${m.name}`.toLocaleLowerCase().includes(w)))
  return (
    <>
      {s.models.length > 12 && <Find main={false} value={find} onChange={setFind} label={`Search the models of ${s.name}`} placeholder="Search" />}
      <ul className="d-settings own-models">
        <Some of={shown} first={60}>{(m) => {
          const unknown = (m.facts.unknown ?? []).map((u) => NOT_KNOWN[u]).filter(Boolean)
          return (
            <ContextMenu key={m.name} items={[
              { label: 'New session with it', lead: <Icon icon={MessageSquarePlus} size="sm" />, disabled: !m.facts.chosen, onSelect: () => void start(m.facts.id) },
              { label: 'What it can do…', lead: <Icon icon={SlidersHorizontal} size="sm" />, onSelect: () => onSay(m) },
              { label: 'Copy the name', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(m.name) },
            ]}>
              <li data-off={m.facts.chosen ? undefined : ''}>
                <span className="own-model">
                  <b title={m.name} dir="auto">{m.facts.name}</b>
                  <small>{known(m)}</small>
                  {unknown.length > 0 && <small>Not known: {unknown.join(', ')}.</small>}
                  {m.facts.note && <small>{m.facts.note}</small>}
                </span>
                <span className="own-model__acts">
                  {unknown.length > 0
                    ? <Button size="sm" variant="ghost" aria-label={`Say what ${m.facts.name} can do`} onClick={() => onSay(m)}>Say it…</Button>
                    : <Tip label="What it can do"><Button size="sm" variant="ghost" iconOnly aria-label={`What ${m.facts.name} can do`} onClick={() => onSay(m)}><Icon icon={SlidersHorizontal} size="sm" /></Button></Tip>}
                  {m.facts.chosen && <Button size="sm" variant="ghost" aria-label={`New session with ${m.facts.name}`} onClick={() => void start(m.facts.id)}>New session</Button>}
                  <Switch label={`Sessions may use ${m.facts.name}`} checked={m.facts.chosen} onChange={(v) => offer(m, v)} />
                </span>
              </li>
            </ContextMenu>
          )
        }}</Some>
        {!shown.length && <li className="own-note">None that match.</li>}
      </ul>
    </>
  )
}

/* ───────── more about it ───────── */

export function OwnServerDetails({ id }: { id: string }) {
  const s = useOwnServers((o) => o.servers?.find((x) => x.id === id))
  if (!s) return null
  return (
    <Fold id="providers.own" title="About it">
      <FactList>
        <Fact name="Program">{s.kind_name}</Fact>
        <Fact name="Address" title={s.address}>{s.address.replace(/^https?:\/\//, '')}</Fact>
        <Fact name="Runs">{low(WHERE[s.place])}</Fact>
        <Fact name="Encrypted">{s.address.startsWith('https:') ? 'yes' : s.place === 'here' ? 'no need here' : 'no'}</Fact>
        <Fact name="Key">{s.key ? `…${s.key.ends_with}, in ${s.key.kept_in === 'keyring' ? 'the keyring' : s.key.kept_in === 'locked' ? 'a locked file' : 'a file'}` : 'none'}</Fact>
        <Fact name="Models offered">{`${s.models.filter((m) => m.facts.chosen).length} of ${s.models.length}`}</Fact>
        {s.looked_at && <Fact name="Last answered" title={longTime(s.looked_at)}>{shortTime(s.looked_at)}</Fact>}
        <Fact name="Costs">nothing</Fact>
      </FactList>
    </Fold>
  )
}

/* ───────── adding, changing, removing ───────── */

/** Where an address leads, looked up a moment after it was typed. Nothing is asked there. */
function useLeads(address: string): { leads: OwnAddress | null; problem: string | null } {
  const [said, setSaid] = useState<{ of: string; leads: OwnAddress | null; problem: string | null } | null>(null)
  const typed = address.trim()
  useEffect(() => {
    if (!typed) return
    let alive = true
    const t = setTimeout(() => {
      whereIs(typed).then((leads) => { if (alive) setSaid({ of: typed, leads, problem: null }) }, (e: Error) => { if (alive) setSaid({ of: typed, leads: null, problem: e.message }) })
    }, 400)
    return () => { alive = false; clearTimeout(t) }
  }, [typed])
  // What was said of what is typed no more is not said of this.
  return typed && said?.of === typed ? said : { leads: null, problem: null }
}

function ServerDialog({ s, onClose }: { s?: OwnServer; onClose: () => void }) {
  const go = useNavigate()
  const field = useId()
  const [address, setAddress] = useState(s?.address ?? '')
  const [name, setName] = useState(s?.name ?? '')
  const [key, setKey] = useState('')
  const [noKey, setNoKey] = useState(false)
  const [even, setEven] = useState(false)
  const [asking, setAsking] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const { leads, problem: astray } = useLeads(address)
  const hasKey = key.trim() !== '' || Boolean(s?.key && !noKey)
  // What is typed anew makes what was said of it before old.
  useEffect(() => setProblem(null), [address, key, noKey])
  const inTheClear = leads?.unencrypted ?? false
  // One that was allowed before stays allowed at the same address.
  const allowed = even || !inTheClear || !hasKey || Boolean(s?.key && s.unencrypted && !key.trim() && address.trim() === s.address)
  const ready = address.trim() !== '' && allowed && (!s || name.trim() !== '')
  const alive = useRef(true)
  useEffect(() => { alive.current = true; return () => { alive.current = false } }, [])
  const save = async () => {
    if (!ready || asking) return
    setAsking(true)
    setProblem(null)
    try {
      if (s) {
        // One whose name leads elsewhere now is asked again with the address it has: saving it says that is right.
        const moved = address.trim() !== s.address || s.state === 'moved'
        await changeOwnServer(s.id, { ...(name.trim() !== s.name ? { name: name.trim() } : null), ...(moved ? { address: address.trim() } : null), ...(noKey ? { key: '' } : key.trim() ? { key: key.trim() } : null), unencrypted_ok: even })
      } else {
        const added = await addOwnServer({ address: address.trim(), name: name.trim() || null, key: key.trim() || null, unencrypted_ok: even })
        toast(`${added.name} is added, with ${added.models.length ? plural(added.models.length, 'model') : 'no model yet'}.`, undefined, 'task-done')
        if (alive.current) go(`/providers/own/${added.id}`)
      }
      if (alive.current) onClose()
    } catch (e) {
      // Closed meanwhile: said where it is still seen.
      if (alive.current) setProblem((e as Error).message)
      else toast(`${s ? s.name : 'The server'} was not ${s ? 'changed' : 'added'}. ${(e as Error).message}`, undefined, 'task-failed')
    }
    if (alive.current) setAsking(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={s ? `Change ${s.name}` : 'Add a model server'}
      text={s ? undefined : 'LM Studio, Ollama, llama.cpp’s server, vLLM, or another that is asked the way OpenAI’s API is. It must be running: Demido asks it for its models.'}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!ready || asking} onClick={() => void save()}>{asking ? 'Asking it…' : s ? 'Save' : 'Add it'}</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); void save() }} onKeyDown={(e) => { if (isSend(e) && (e.target as Element).matches('.d-input')) { e.preventDefault(); void save() } }}>
        <div className="d-field">
          <label className="d-field__label" htmlFor={`${field}-address`}>Address</label>
          <input id={`${field}-address`} className="d-input d-input--mono" autoFocus autoComplete="off" spellCheck={false} inputMode="url" placeholder="127.0.0.1:1234" aria-describedby={`${field}-leads`} value={address} onChange={(e) => setAddress(e.target.value)} />
          <span id={`${field}-leads`} className="d-field__help" role="status">
            {astray ?? (leads ? (leads.place === 'elsewhere' ? 'On the internet: what you say to its models is sent there.' : `${WHERE[leads.place]}: what you say to its models stays ${leads.place === 'here' ? 'here' : 'at home'}.`) : 'As the program shows it, with or without http:// and /v1.')}
          </span>
          {!s && (
            <span className="own-usual" role="group" aria-label="Where each program usually is">
              {USUAL.map((u) => <Button key={u.name} type="button" size="sm" pressed={address.trim() === u.address} title={u.address} onClick={() => setAddress(u.address)}>{u.name}</Button>)}
            </span>
          )}
        </div>
        <label className="d-field">
          <span className="d-field__label">Name</span>
          <input className="d-input" maxLength={40} autoComplete="off" placeholder={s ? undefined : 'Its program’s name'} value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <div className="d-field">
          <label className="d-field__label" htmlFor={`${field}-key`}>Key</label>
          <input id={`${field}-key`} aria-describedby={`${field}-key-help`} className="d-input d-input--mono" type="password" autoComplete="off" spellCheck={false} disabled={noKey} placeholder={s?.key ? `…${s.key.ends_with} is kept` : 'Most need none'} value={key} onChange={(e) => setKey(e.target.value)} />
          <span id={`${field}-key-help`} className="d-field__help">{s?.key ? 'Leave it empty to keep the one it has.' : 'Only if you set one in the server.'} It is never shown again, and sent only to this server.</span>
        </div>
        {s?.key && <Toggle label="It needs no key any more: delete the one Demido keeps" checked={noKey} onChange={(v) => { setNoKey(v); if (v) setKey('') }} />}
        {inTheClear && (
          <Signal level="caution">
            This address is on the internet and is not encrypted: anyone on the way could read {hasKey ? 'the key, and ' : ''}everything you say. Use its https address if it has one.
            {hasKey && !(s?.unencrypted && allowed && !even) && <div className="own-even"><Toggle label="Send the key even so" checked={even} onChange={setEven} /></div>}
          </Signal>
        )}
        {problem && <Signal level="error">{problem}</Signal>}
      </form>
    </Dialog>
  )
}

function RemoveDialog({ s, at, onClose }: { s: OwnServer; at?: string; onClose: () => void }) {
  const go = useNavigate()
  const remove = async () => {
    onClose()
    try {
      await removeOwnServer(s.id)
      toast(`${s.name} is removed from Demido.`, undefined, 'task-done')
      if (at === `own/${s.id}`) go('/providers')
    } catch (e) {
      toast(`Not removed. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Remove ${s.name}?`}
      text={<>Demido forgets this server{s.key ? ', its key' : ''} and what you said of its models. Nothing changes at the server itself. Sessions that used it keep what was said, and need another model to go on.</>}
      actions={<><Button onClick={onClose}>Keep it</Button><Button variant="danger" onClick={() => void remove()}>Remove it</Button></>} />
  )
}

type Told = 'server' | 'yes' | 'no'
const told = (v: boolean | null): Told => (v === null ? 'server' : v ? 'yes' : 'no')
const asSaid = (v: Told): boolean | null => (v === 'server' ? null : v === 'yes')

/** What the person knows of a model and its server does not say, or says wrong. */
function ModelDialog({ s, m, onClose }: { s: OwnServer; m: OwnModel; onClose: () => void }) {
  const field = useId()
  const [context, setContext] = useState(m.said.context_length?.toString() ?? '')
  const [images, setImages] = useState(told(m.said.images))
  const [thinks, setThinks] = useState(told(m.said.thinks))
  const [problem, setProblem] = useState<string | null>(null)
  const unknown = m.facts.unknown ?? []
  const save = () => {
    const said: OwnSaid = { context_length: context.trim() ? Math.round(Number(context)) : null, images: asSaid(images), thinks: asSaid(thinks) }
    changeOwnModel(s.id, m.name, { said }).then(onClose, (e: Error) => setProblem(e.message))
  }
  // Only what was not said by the person is the server's.
  const says = (what: 'images' | 'thinking', said: boolean | null, is: boolean) => (said !== null ? null : <span className="d-field__help">{unknown.includes(what) ? 'The server does not say.' : `The server says ${is ? 'yes' : 'no'}.`}</span>)
  const choice = [{ value: 'server' as Told, label: 'As it says' }, { value: 'yes' as Told, label: 'Yes' }, { value: 'no' as Told, label: 'No' }]
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={m.facts.name} text="What the server does not say of this model, you can. Demido goes by what is here."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" onClick={save}>Save</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); save() }}>
        <div className="d-field">
          <label className="d-field__label" htmlFor={field}>How many tokens a conversation may hold</label>
          <input id={field} aria-describedby={`${field}-help`} className="d-input" type="number" min={1024} max={m.most_context ?? undefined} step={1024} inputMode="numeric" autoFocus value={context} onChange={(e) => setContext(e.target.value)}
            placeholder={m.said.context_length ? 'As the server says' : m.facts.context_length ? `${count(m.facts.context_length)}, as the server says` : 'Not known: 4,096 is taken'} />
          <span id={`${field}-help`} className="d-field__help">What the server really gives it{m.most_context ? `, at most ${count(m.most_context)}` : ''}. Said too high, the server may cut off the beginning without a word.</span>
        </div>
        <div className="d-field"><span className="d-field__label">Takes pictures</span><Segmented small label="Takes pictures" value={images} onChange={setImages} options={choice} />{says('images', m.said.images, m.facts.takes.includes('images'))}</div>
        <div className="d-field"><span className="d-field__label">Thinks before it answers</span><Segmented small label="Thinks before it answers" value={thinks} onChange={setThinks} options={choice} />{says('thinking', m.said.thinks, m.facts.thinking.length > 0)}</div>
        {problem && <Signal level="error">{problem}</Signal>}
      </form>
    </Dialog>
  )
}
