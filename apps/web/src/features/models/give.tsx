/* The models on this computer, given to other programs (DECISIONS C22): whether they may ask, where, with which keys, and
   what they asked. The log has no texts, and says so. */
import { useEffect, useRef, useState } from 'react'
import { Ban, CircleAlert, CircleCheck, CircleDashed, CircleStop, Copy, Ellipsis, KeyRound, Laptop, Network, Pencil, Plus, ScrollText, Trash2 } from 'lucide-react'
import { clearGivenLog, makeKey, readGivenLog, renameKey, takeBack, useGiven, watchGiven, type GivenKey, type GivenLine } from '@/data/given'
import { useLocal } from '@/data/local-models'
import { useSettings } from '@/data/settings'
import { CoreRow } from '@/features/settings/rows'
import { Button, ContextMenu, Dialog, Empty, Icon, Menu, Section, Segmented, SettingRow, Signal, Skeleton, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { ago, moment, plural, shortCount } from '@/ui/format'
import { Find } from '@/ui/list'
import { Main } from '@/ui/screen'
import { NameDialog } from './parts'
import { took } from './words'

const WHAT: Record<string, string> = { chat: 'An answer', text: 'A text', embeddings: 'Texts compared', responses: 'An answer', messages: 'An answer', count: 'A count of tokens', models: 'The list of models' }
const STATE = {
  going: { icon: CircleDashed, words: 'Being answered' }, done: { icon: CircleCheck, words: 'Answered' }, stopped: { icon: CircleStop, words: 'It left before the end' },
  failed: { icon: CircleAlert, words: 'Not answered' }, refused: { icon: Ban, words: 'Refused' },
} as const

/* ───────── where a program asks ───────── */

type Way = 'address' | 'python' | 'curl'
function howTo(way: Way, address: string, model: string): string {
  if (way === 'python') return `from openai import OpenAI\n\nclient = OpenAI(base_url="${address}", api_key="your key")\nanswer = client.chat.completions.create(\n    model="${model}",\n    messages=[{"role": "user", "content": "Hello"}],\n)\nprint(answer.choices[0].message.content)`
  if (way === 'curl') return `curl ${address}/chat/completions \\\n  -H "Authorization: Bearer your key" \\\n  -H "Content-Type: application/json" \\\n  -d '{"model": "${model}", "messages": [{"role": "user", "content": "Hello"}]}'`
  return `OPENAI_BASE_URL=${address}\nOPENAI_API_KEY=your key\nOPENAI_MODEL=${model}`
}
function Where({ address, remote, beyond }: { address: string | null; remote: string | null; beyond: boolean }) {
  const [way, setWay] = useState<Way>('address')
  const model = useLocal((s) => s.list?.models[0]?.id) ?? 'the model’s name'
  if (!address) return <Signal level="caution">Demido does not say where it listens. Start it again, and the address is here.</Signal>
  const words = howTo(way, address, model)
  const line = (icon: typeof Laptop, label: string, at: string, desc: string) => (
    <SettingRow icon={icon} label={label} desc={<><span className="d-mono">{at}</span><br />{desc}</>}>
      <Button size="sm" variant="ghost" onClick={() => void copyText(at, 'The address is copied.')}><Icon icon={Copy} size="sm" />Copy</Button>
    </SettingRow>
  )
  return (
    <>
      <div className="d-settings">
        {line(Laptop, 'On this computer', address, 'Also called “base URL” or “endpoint”. For what asks as Anthropic’s API is asked, leave the /v1 away.')}
        {remote && line(Network, 'From your other devices', remote, beyond ? 'With a key, wherever Demido is reached from.' : 'Refused, until you allow it above.')}
      </div>
      <div className="mdl-howto">
        <div><Segmented small label="How to ask" value={way} onChange={setWay} options={[{ value: 'address', label: 'Settings' }, { value: 'python', label: 'Python' }, { value: 'curl', label: 'curl' }]} />
          <Button size="sm" variant="ghost" onClick={() => void copyText(words)}><Icon icon={Copy} size="sm" />Copy</Button></div>
        <pre tabIndex={0} aria-label="An example">{words}</pre>
      </div>
    </>
  )
}

/* ───────── keys ───────── */

/** The new key, this once. */
function NewKey({ made, onClose }: { made: { key: GivenKey; secret: string }; onClose: () => void }) {
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`The key for “${made.key.name}”`} text="Copy it now: Demido does not keep it, and cannot show it again. If it is lost, take it back and make another."
      actions={<><Button onClick={onClose}>Done</Button><Button variant="primary" onClick={() => void copyText(made.secret, 'The key is copied.')}><Icon icon={Copy} size="sm" />Copy the key</Button></>}>
      <input className="d-input d-input--mono" readOnly aria-label="The key" value={made.secret} onFocus={(e) => e.target.select()} />
    </Dialog>
  )
}

function Keys({ keys, onLog }: { keys: GivenKey[]; onLog: (k: GivenKey) => void }) {
  const [ask, setAsk] = useState<{ what: 'name' | 'back'; key: GivenKey } | null>(null)
  if (!keys.length) return <Empty compact icon={KeyRound} title="No keys yet" text="A program asks with a key of its own, so you can tell who asked, and take one back without the others." />
  return (
    <div className="d-settings">
      {keys.map((k) => {
        const menu: MenuEntry[] = [
          { label: 'What it asked', lead: <Icon icon={ScrollText} size="sm" />, disabled: !k.asked, onSelect: () => onLog(k) },
          { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setAsk({ what: 'name', key: k }) },
          { kind: 'sep' },
          { label: 'Take it back…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setAsk({ what: 'back', key: k }) },
        ]
        return (
          <ContextMenu key={k.id} items={menu}><div>
            <SettingRow icon={KeyRound} label={k.name} desc={<><span className="d-mono">{k.start}…</span> · {k.last_used_at ? `last used ${ago(k.last_used_at)}` : 'never used'}{k.asked > 0 && ` · asked ${plural(k.asked, 'time')} in 30 days`}</>}>
              <Menu align="end" items={menu} trigger={<Button variant="ghost" size="sm" iconOnly aria-label={`More for ${k.name}`}><Icon icon={Ellipsis} size="sm" /></Button>} />
            </SettingRow>
          </div></ContextMenu>
        )
      })}
      {ask?.what === 'name' && <NameDialog title="Rename the key" label="Name" value={ask.key.name} go="Rename" onGo={async (name) => Boolean(await renameKey(ask.key.id, name))} onClose={() => setAsk(null)} />}
      {ask?.what === 'back' && (
        <Dialog open onOpenChange={(o) => !o && setAsk(null)} title={`Take back “${ask.key.name}”?`} text="Whatever has this key is refused from now on. It cannot be undone; you can make another key."
          actions={<><Button onClick={() => setAsk(null)}>Keep it</Button><Button variant="danger" onClick={() => { void takeBack(ask.key.id); setAsk(null) }}>Take it back</Button></>} />
      )}
    </div>
  )
}

/* ───────── the log ───────── */

function Line({ l }: { l: GivenLine }) {
  const s = STATE[l.state]
  const who = [l.program, l.key_name && l.key_name !== l.program ? l.key_name : null].filter(Boolean).join(' · ') || 'A program without a key'
  const how = [
    l.state === 'done' ? null : [s.words, l.why].filter(Boolean).join(': '),
    l.read !== null || l.written !== null ? `${[l.read !== null ? `${shortCount(l.read)} read` : null, l.written !== null ? `${shortCount(l.written)} written` : null].filter(Boolean).join(', ')}` : null,
    l.took_ms !== null && l.took_ms >= 100 && l.state !== 'refused' ? took(l.took_ms) : null, l.source ? `from ${l.source}` : null,
  ].filter(Boolean).join(' · ')
  return (
    <li className="mdl-line">
      <span className="mdl-dl__lead" data-state={l.state}><Icon icon={s.icon} size="sm" label={s.words} /></span>
      <span className="mdl-line__who" title={who} dir="auto">{who}</span><time dateTime={new Date(l.at).toISOString()} title={moment(l.at)}>{ago(l.at)}</time>
      <span className="mdl-line__what">{[WHAT[l.what] ?? l.what, l.model].filter(Boolean).join(' · ')}{how && <><br />{how}</>}</span>
    </li>
  )
}

function Log({ keys, only, setOnly }: { keys: GivenKey[]; only: string | null; setOnly: (id: string | null) => void }) {
  const changed = useGiven((s) => s.changed)
  const [q, setQ] = useState('')
  const [at, setAt] = useState<{ lines: GivenLine[]; more: boolean } | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [clearing, setClearing] = useState(false)
  const turn = useRef(0)
  useEffect(() => {
    const mine = ++turn.current
    const soon = setTimeout(() => readGivenLog(q, only).then((log) => { if (mine === turn.current) { setAt(log); setError(null) } }, (e: Error) => { if (mine === turn.current) setError(e.message) }), q ? 250 : 0)
    return () => clearTimeout(soon)
  }, [q, only, changed])
  const more = () => {
    const mine = turn.current
    readGivenLog(q, only, at!.lines.at(-1)!.id).then((log) => { if (mine === turn.current) setAt((was) => ({ lines: [...(was?.lines ?? []), ...log.lines], more: log.more })) }, (e: Error) => setError(e.message))
  }
  const some = Boolean(q.trim() || only)
  return (
    <Section title="What they asked" about="Which program asked for which model, when, and how much was read and written. Never what was asked or answered. It is kept for 30 days, on this computer only."
      action={at && (at.lines.length > 0 || some) ? <Button size="sm" variant="ghost" onClick={() => setClearing(true)}>Delete the log…</Button> : undefined}>
      {at && (at.lines.length > 0 || some) && <Find main={false} value={q} onChange={setQ} label="Search what they asked" placeholder="Search" onClear={() => setOnly(null)}
        filters={keys.length ? [{ heading: 'Asked with' }, ...keys.map((k) => ({ id: k.id, label: k.name, icon: KeyRound, on: only === k.id, toggle: () => setOnly(only === k.id ? null : k.id) }))] : undefined} />}
      {error && <Signal level="caution">The log could not be read. {error}</Signal>}
      {!at ? !error && <Skeleton rows={3} lead /> : !at.lines.length ? (some ? <p className="mdl-none">Nothing in it matches.</p> : <Empty compact icon={ScrollText} title="Nobody asked yet" />)
        : <><ul className="d-settings mdl-log">{at.lines.map((l) => <Line key={l.id} l={l} />)}</ul>{at.more && <Button className="mdl-more" variant="ghost" size="sm" onClick={more}>Show more</Button>}</>}
      {clearing && <Dialog open onOpenChange={(o) => !o && setClearing(false)} title="Delete the log?" text="Who asked for what is deleted from this computer. The keys stay."
        actions={<><Button onClick={() => setClearing(false)}>Keep it</Button><Button variant="danger" onClick={() => { setClearing(false); void clearGivenLog() }}>Delete</Button></>} />}
    </Section>
  )
}

/* ───────── the page ───────── */

export function GiveMain() {
  const { state, error } = useGiven()
  const core = useSettings((s) => s.core)
  const [asking, setAsking] = useState(false)
  const [made, setMade] = useState<{ key: GivenKey; secret: string } | null>(null)
  const [only, setOnly] = useState<string | null>(null)
  useEffect(watchGiven, [])
  const row = (id: string) => core[id] && <CoreRow key={id} entry={core[id]!} />
  return (
    <Main title="For other programs" sub={state ? (state.on ? [state.beyond ? 'On, also for your other devices' : 'On, for this computer only', state.going ? `${plural(state.going, 'answer')} being written` : null].filter(Boolean).join(' · ') : 'Off') : undefined}
      actions={<Button size="sm" variant="primary" disabled={!state} onClick={() => setAsking(true)}><Icon icon={Plus} size="sm" />New key…</Button>}>
      <div className="app-page"><div className="app-page__inner mdl-page">
        {error && !state ? <Signal level="caution" actions={<Button size="sm" onClick={watchGiven}>Try again</Button>}>This could not be read. {error}</Signal> : !state ? <Skeleton rows={5} /> : (
          <div className="app-cols">
            <div>
              <Section title="Who may ask" about="Editors, note apps and scripts that can use OpenAI’s or Anthropic’s API can use the models on this computer in its place: free, and with nothing leaving it.">
                <div className="d-settings">{row('models.give')}{state.on && <>{row('models.giveBeyond')}{row('models.giveLoads')}{row('models.giveOrigins')}</>}</div>
              </Section>
              <Section title="Keys"><Keys keys={state.keys} onLog={(k) => setOnly(k.id)} /></Section>
            </div>
            <div>
              <Section title="Where they ask"><Where address={state.address} remote={state.remote_address} beyond={state.beyond} /></Section>
              <Log keys={state.keys} only={only} setOnly={setOnly} />
            </div>
          </div>
        )}
      </div></div>
      {asking && <NameDialog title="A new key" text="Name it after the program it is for." label="Name" placeholder="My editor" go="Make the key" onGo={async (name) => { const got = await makeKey(name); if (got) setMade(got); return Boolean(got) }} onClose={() => setAsking(false)} />}
      {made && <NewKey made={made} onClose={() => setMade(null)} />}
    </Main>
  )
}
