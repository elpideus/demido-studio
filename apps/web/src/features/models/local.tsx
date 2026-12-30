/* A model on this computer: its row in the list, its page, and more about it at the right. */
import { useCallback, useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { AudioLines, Brain, Copy, Eye, FlaskConical, FolderOpen, FolderOutput, MessageCircleHeart, MessageSquarePlus, Power, PowerOff, SlidersHorizontal, Trash2, Video, Wrench } from 'lucide-react'
import { deleteLocal, loadLocal, stopTrying, unloadLocal, unloadsIn, useLocal, type LocalModel, type ModelList } from '@/data/local-models'
import { FIRST_MODEL } from '@/data/model-choices'
import { farOf, passOver, stopMoving, takeNewer, useCare } from '@/data/model-care'
import { nameOf } from '@/data/model-names'
import { useDownloads } from '@/data/hub'
import { newSession } from '@/data/real-sessions'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, Dialog, Glyph, Icon, Signal, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { dayMonth, shortSize } from '@/ui/format'
import { Fact, FactList, Fold, List, Row } from '@/ui/list'
import { Main } from '@/ui/screen'
import { HowPart } from './how'
import { MovingBar } from './move'
import { Bar, CanDo, CardMemory, type Can } from './parts'
import { SamplingPart } from './sampling'
import { SightPart, type Sight } from './sight'
import { ToolsPart, tryTools } from './tools'
import { gb, measuredOf, notWhole, seesHere, stateOf, tokens, traits, wait } from './words'

/** Draws again every few seconds so that a countdown moves. Asks nothing of anyone. */
function useNow(everyMs: number): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => { const t = setInterval(() => setNow(Date.now()), everyMs); return () => clearInterval(t) }, [everyMs])
  return now
}

/** What is asked for in a dialog: from a model's row, or from its page. */
export type Asked = { what: 'delete' | 'words' | 'move'; id: string }

/** What can be done with a model on this computer: behind the arrow on its page, and on its row. */
export function useLocalMenu(ask: (a: Asked) => void): (m: LocalModel) => MenuEntry[] {
  const go = useNavigate()
  const waiting = useLocal((s) => s.waiting)
  const trying = useLocal((s) => s.trying)
  const runtime = useLocal((s) => Boolean(s.list?.engine.runtime))
  const first = useSetting<string>(FIRST_MODEL, '')
  const moving = useMoving()
  return (m) => {
    const busy = Boolean(waiting[m.id]) || m.state === 'loading' || moving(m.id) !== null
    return [
      { label: 'New session with it', lead: <Icon icon={MessageSquarePlus} size="sm" />, disabled: !runtime, onSelect: () => void startWith(m.id, go) },
      { label: 'Begin new sessions with it', lead: <Icon icon={MessageCircleHeart} size="sm" />, checked: first === m.id, onSelect: () => beginWith(first === m.id ? null : m.id) },
      m.state === 'loaded'
        ? { label: 'Unload', lead: <Icon icon={PowerOff} size="sm" />, disabled: busy, onSelect: () => void unloadLocal(m.id) }
        : { label: 'Load', lead: <Icon icon={Power} size="sm" />, disabled: busy || !runtime, onSelect: () => void loadLocal(m.id) },
      { kind: 'sep' },
      { label: 'How it picks its words…', lead: <Icon icon={SlidersHorizontal} size="sm" />, onSelect: () => ask({ what: 'words', id: m.id }) },
      trying[m.id]
        ? { label: 'Stop trying its tools', lead: <Icon icon={FlaskConical} size="sm" />, onSelect: () => void stopTrying(m.id) }
        : { label: 'Try how it uses tools', lead: <Icon icon={FlaskConical} size="sm" />, disabled: !runtime, onSelect: () => tryTools(m.id) },
      { label: 'Copy the name', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(m.id) },
      { kind: 'sep' },
      { label: 'Move to another folder…', lead: <Icon icon={FolderOutput} size="sm" />, disabled: busy, onSelect: () => ask({ what: 'move', id: m.id }) },
      { label: 'Delete…', hint: m.folder && !m.deletable ? 'only in your folder' : undefined, lead: <Icon icon={Trash2} size="sm" />, danger: true, disabled: busy || Boolean(m.folder && !m.deletable), onSelect: () => ask({ what: 'delete', id: m.id }) },
    ]
  }
}
/** Which model new sessions begin with; `null`: the one that is loaded or was used last. */
function beginWith(id: string | null) {
  setSetting(FIRST_MODEL, id ?? '')
  toast(id ? `New sessions begin with ${nameOf(id).name}, and so does what you ask Demido.` : 'New sessions begin with the model that is loaded, or the one you used last.', undefined, 'task-done')
}
/** How far a model that is being moved is, in hundredths; `null` for one that is not. */
function useMoving(): (id: string) => number | null {
  const m = useCare((s) => s.moving)
  return (id) => (m?.state === 'moving' && m.models.includes(id) && !m.moved.includes(id) ? (m.now === id || m.models.length === 1 ? farOf(m) : 0) : null)
}
async function startWith(id: string, go: ReturnType<typeof useNavigate>) {
  const made = await newSession(id)
  if (made) go(`/sessions/${made}`)
}

export function LocalRow({ m, current, menu, onOpen }: { m: LocalModel; current: boolean; menu: MenuEntry[]; onOpen: () => void }) {
  const waiting = useLocal((s) => s.waiting[m.id])
  const far = useLocal((s) => s.progress[m.id]) ?? 0
  const s = stateOf(m, waiting), { name, pack } = nameOf(m.id)
  const first = useSetting<string>(FIRST_MODEL, '') === m.id
  const newer = useCare((c) => Boolean(c.newer?.models.some((n) => n.model === m.id)))
  const moved = useMoving()(m.id)
  const now = moved !== null ? (moved > 0 ? `Moving · ${Math.floor(moved)}%` : 'To be moved') : s.busy ? `${s.words}${s.words === 'Loading' && far > 0 && far < 1 ? ` · ${Math.round(far * 100)}%` : ''}` : s.live ? `Loaded${m.needs_mb !== null ? ` · ${gb(m.needs_mb)} of memory` : ''}` : null
  return (
    <Row name={m.id} title={<span title={m.id}>{name}</span>} current={current} menu={menu} onSelect={onOpen}
      lead={<Glyph name={s.glyph} tone={s.live ? 'live' : undefined} busy={s.busy} label={s.words} />}
      badge={newer ? <span className="d-badge">Newer</span> : undefined}
      sub={now ?? ([pack, first ? 'begins new sessions' : null, ...traits(m)].filter(Boolean).join(' · ') || s.words)} end={shortSize(m.size)} />
  )
}

/** What it can do, as the runtime and Demido's own trials say. */
function abilities(m: LocalModel, sight: Sight, trying: boolean): Can[] {
  const tried = measuredOf(m), sees = sight.st?.sees ?? seesHere(m), score = sight.st?.sight ?? m.sight
  const levels = m.thinking?.length === 1 && m.thinking[0] === 'on' ? 'On or off' : m.thinking?.length ? `${m.thinking.join(', ')}`.replace(/^./, (c) => c.toUpperCase()) : ''
  const describer = sight.seers?.chosen ?? sight.seers?.seers[0]?.id
  const hears = m.takes ? m.takes.includes('sound') : null
  return [
    { icon: Wrench, on: tried ? tried.right > 0 : null, name: tried ? (tried.right > 0 ? 'Uses tools' : 'Gets tools wrong') : 'Tools', text: trying ? 'Being tried now' : tried ? `Right in ${tried.right} of ${tried.of} requests` : 'Not tried yet' },
    { icon: Brain, on: m.thinking ? m.thinking.length > 0 : null, name: m.thinking === null ? 'Thinking' : m.thinking.length ? 'Thinks first' : 'Does not think first', text: m.thinking === null ? 'Known once it has been loaded' : m.thinking.length ? `${levels}, in each session` : 'It answers at once' },
    { icon: Eye, on: sees, name: sees === null ? 'Pictures' : sees ? 'Sees' : 'Does not see', text: sees === null ? 'Known once it has been loaded' : sees ? (score ? `${score[0]} of ${score[1]} test pictures right` : 'Reads the pictures you give it') : describer ? <>{nameOf(describer).name} looks for it</> : 'No model here looks for it' },
    { icon: AudioLines, on: hears, name: hears === null ? 'Sound' : hears ? 'Hears' : 'Does not hear', text: hears === null ? 'Known once it has been loaded' : hears ? 'Takes sound as it is' : 'Voice writes down what you say' },
    ...(m.takes?.includes('video') ? [{ icon: Video, on: true, name: 'Watches', text: 'Takes videos as they are' }] : []),
  ]
}

export function LocalMain({ m, list, sight, menu, asked, ask, onRuntime }: { m: LocalModel; list: ModelList; sight: Sight; menu: MenuEntry[]; asked: Asked | null; ask: (a: Asked | null) => void; onRuntime: () => void }) {
  const go = useNavigate()
  const readAt = useLocal((s) => s.readAt)
  const waiting = useLocal((s) => s.waiting[m.id])
  const far = useLocal((s) => s.progress[m.id]) ?? 0
  const trying = useLocal((s) => Boolean(s.trying[m.id]))
  const now = useNow(5000)
  const e = list.engine, s = stateOf(m, waiting), { name, pack } = nameOf(m.id)
  const left = m.state === 'loaded' ? unloadsIn(m, readAt, now) : null
  const words = asked?.what === 'words' && asked.id === m.id
  const first = useSetting<string>(FIRST_MODEL, '') === m.id
  const moving = useCare((c) => (c.moving?.state === 'moving' && c.moving.models.includes(m.id) && !c.moving.moved.includes(m.id) ? c.moving : null))
  const heard = useCallback(() => ask(null), [ask])
  return (
    <Main title={name} menu={menu} sub={[pack, s.words, left !== null ? `unloads in ${wait(left)} if unused` : null, first ? 'new sessions begin with it' : null].filter(Boolean).join(' · ')}
      actions={<>
        {m.state === 'loaded' ? <Button size="sm" variant="ghost" disabled={s.busy} onClick={() => void unloadLocal(m.id)}>{waiting === 'unloading' ? 'Unloading…' : 'Unload'}</Button>
          : <Button size="sm" variant="ghost" disabled={s.busy || !e.runtime || Boolean(moving)} onClick={() => void loadLocal(m.id)}>{s.busy ? `${s.words}…` : 'Load'}</Button>}
        <Button size="sm" variant="primary" disabled={!e.runtime} onClick={() => void startWith(m.id, go)}>New session with it</Button>
      </>}>
      <div className="app-page"><div className="app-page__inner mdl-page">
        {!e.runtime && <Signal level="caution" actions={<Button size="sm" onClick={onRuntime}>See the runtime</Button>}>Nothing can be loaded yet: there is no runtime here that starts.</Signal>}
        {notWhole(m) && <Signal level="caution">This file is only {shortSize(m.size)}: too small to be a model. Its download may not have finished.</Signal>}
        {s.words === 'Loading' && <div className="mdl-loading"><span>Putting it on the graphics card{far > 0 && far < 1 ? `: ${Math.round(far * 100)}%` : ''}</span><Bar part={far * 100} unknown={far <= 0} label="Loading" /></div>}
        {moving && <div className="mdl-moving"><MovingBar m={moving} /><Button size="sm" variant="ghost" onClick={() => void stopMoving()}>Stop</Button></div>}
        <NewerPart id={m.id} />
        <div className="app-cols">
          <div>
            <CanDo all={abilities(m, sight, trying)} />
            <HowPart m={m} />
            <SamplingPart key={m.id} id={m.id} asked={words} onAsked={heard} />
          </div>
          <div>
            <ToolsPart m={m} canLoad={Boolean(e.runtime)} />
            <SightPart key={m.id} m={m} sight={sight} canLoad={Boolean(e.runtime)} />
          </div>
        </div>
      </div></div>
    </Main>
  )
}

/** That a newer version of it is where it came from, and what can be done about that. */
function NewerPart({ id }: { id: string }) {
  const n = useCare((s) => s.newer?.models.find((x) => x.model === id))
  const coming = useDownloads((s) => s.list.some((d) => d.replaces === id && d.state !== 'done'))
  if (!n) return null
  const when = n.changed && !Number.isNaN(Date.parse(n.changed)) ? ` It is from ${dayMonth(Date.parse(n.changed))}.` : ''
  return coming ? <Signal level="note">Its newer version is among the downloads. This one stays until that is here whole.</Signal>
    : <Signal level="note" actions={<><Button size="sm" onClick={() => void takeNewer(id)}>Download it · {shortSize(n.size)}</Button><Button size="sm" variant="ghost" onClick={() => void passOver(id)}>Not this one</Button></>}>There is a newer version of it at {n.from.replace(/^https?:\/\//, '')}.{when} It takes the place of this one once it is here whole and checked; your settings stay.</Signal>
}

export function LocalDetails({ m, folder, onFolders, onMove }: { m: LocalModel; folder: string; onFolders: () => void; onMove: () => void }) {
  const where = m.folder ?? folder
  const path = `${where.replace(/[\\/]$/, '')}${where.includes('\\') ? '\\' : '/'}${m.file}`
  return (
    <>
      <CardMemory m={m} />
      <Fold id="models.facts" title="This model">
        <FactList>
          <Fact name="Size">{shortSize(m.size)}</Fact>
          <Fact name="Room now">{tokens(m.context)}</Fact>
          <Fact name="Can hold">{m.context_length !== null ? tokens(m.context_length) : 'not known yet'}</Fact>
          <Fact name="Thinking">{m.thinking === null ? 'not known yet' : !m.thinking.length ? 'no' : m.thinking.length === 1 && m.thinking[0] === 'on' ? 'on or off' : m.thinking.join(', ')}</Fact>
          <Fact name="Takes in">{m.takes === null ? 'not known yet' : ['text', ...m.takes].join(', ')}</Fact>
          <Fact name="Speed">{m.tokens_per_second !== null ? `${m.tokens_per_second < 10 ? m.tokens_per_second.toFixed(1) : Math.round(m.tokens_per_second)} tokens/s` : 'not known yet'}</Fact>
          <Fact name="Loads in">{m.loads_in_ms !== null ? `${(m.loads_in_ms / 1000).toFixed(1)} s` : 'not loaded yet'}</Fact>
        </FactList>
      </Fold>
      <Fold id="models.where" title="Where it is kept">
        <FactList>
          <Fact name="File" title={m.file}>{m.file.split(/[\\/]/).at(-1)}</Fact>
          <Fact name="Folder" title={where}>{where.split(/[\\/]/).filter(Boolean).at(-1)}</Fact>
        </FactList>
        <List label="Where it is kept">
          <Row lead={<Icon icon={Copy} />} title="Copy the path" opens={false} onSelect={() => void copyText(path)} />
          <Row lead={<Icon icon={FolderOutput} />} title="Move to another folder…" opens={false} onSelect={onMove} />
          <Row lead={<Icon icon={FolderOpen} />} title="Folders of models…" opens={false} onSelect={onFolders} />
        </List>
      </Fold>
    </>
  )
}

export function DeleteDialog({ m, onClose }: { m: LocalModel; onClose: () => void }) {
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Delete ${nameOf(m.id).name}?`}
      text={<>{m.file} goes from {m.folder ?? 'the models folder'}{m.state === 'loaded' ? ', after it is unloaded' : ''}, and {shortSize(m.size)} of the disk is free again. It cannot be undone; a downloaded model can be downloaded again. Sessions that use it keep their messages, and need another model to go on.</>}
      actions={<><Button onClick={onClose}>Keep it</Button><Button variant="danger" onClick={() => { onClose(); void deleteLocal(m.id) }}>Delete {shortSize(m.size)}</Button></>} />
  )
}
