/* The message box of a session, and what stands with it: what is added to a message ("+"), the model, how much it may do
   before it asks, how long it thinks, how full the conversation is; above it, what waits to be sent and the servers the
   session runs. */
import { useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { ArrowUp, AudioLines, Brain, FolderOpen, Image as ImageIcon, ImagePlus, ListChecks, Loader, Mic, MicOff, Network, Plus, RotateCcw, ShieldCheck, ShieldOff, Square, TriangleAlert, UserRound, X } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { back, draftOf, dropDraft, setDraft, under, useDraft } from '@/data/drafts'
import { useDownloads } from '@/data/hub'
import { useLocal } from '@/data/local-models'
import { DRAGGED, moveTo, type Dragged } from '@/data/places'
import { modelName, useProviders } from '@/data/providers'
import { changeSession, keepPicture, makeShorter, pictureUrl, queueMessage, say, sendNow, setUpSandbox, stopAnswer, takeBack, useReal, type CorePicture, type Sandbox, type SessionDetail } from '@/data/real-sessions'
import { fileUrl } from '@/data/session-files'
import { getSeer, lendSight, readSeers, readSight, seerName, seesOf, useSight, type Seers, type SightState } from '@/data/sight'
import { toast } from '@/data/toasts'
import { Dictation, type Dictated } from '@/data/voice'
import { useHolds } from '@/data/holds'
import { Button, Glyph, Icon, Menu, Tip, type MenuEntry } from '@/ui'
import { shortCount, shortSize } from '@/ui/format'
import { inFront, isSend } from '@/ui/keys'
import { useScreen } from '@/ui/screen'
import { useControls } from './controls'
import { NOTHING, placeOf, useInserted, type Said } from './draft'
import { ServersBar } from './servers'

/** What the session works with, in the box's bar: a sign, a word or two, and a menu. */
function Chip({ icon, glyph, label, title, tone, items, keep }: { icon?: LucideIcon; glyph?: React.ReactNode; label: string; title: string; tone?: string; items: MenuEntry[]; /** Its words stay where there is little room. */ keep?: boolean }) {
  return (
    <Tip label={title}>
      <span className="chat__chip-at" data-keep={keep ? '' : undefined}>
        <Menu side="top" items={items} trigger={
          <button type="button" className="chat__chip" data-tone={tone} aria-label={`${title}: ${label}`}>
            {glyph ?? (icon && <Icon icon={icon} size="sm" />)}<span className="chat__chip-label">{label}</span>
          </button>
        } />
      </span>
    </Tip>
  )
}

/** The sandbox, set up from here where the core's computer allows it (Windows, DECISIONS T27). */
export function SetUpSandbox({ id }: { id: string }) {
  const [busy, setBusy] = useState(false)
  return <Tip label="Windows asks for an administrator once. Programs then run as a user of Demido's own, with no network."><Button size="sm" disabled={busy} onClick={() => { setBusy(true); void setUpSandbox(id).finally(() => setBusy(false)) }}>{busy ? 'Windows asks first…' : 'Set up the sandbox'}</Button></Tip>
}

/** The folder this session may work in, typed as a path: a folder on the computer the core runs on. */
export function FolderForm({ id, folder, sandbox, onDone }: { id: string; folder: string | null; sandbox?: Sandbox | null; onDone?: () => void }) {
  const [path, setPath] = useState(folder ?? '')
  const shut = Boolean(sandbox && sandbox.kind !== 'none')
  return (
    <form className="chat__where" onSubmit={(e) => { e.preventDefault(); void changeSession(id, { folder: path.trim() }).then(() => onDone?.()) }}>
      <div className="app-row" style={{ gap: 'var(--d-space-6)' }}>
        <input className="d-input d-mono" style={{ flex: 1, minWidth: 0 }} aria-label="The folder, as a full path" placeholder="/home/you/project" value={path} onChange={(e) => setPath(e.target.value)} autoFocus spellCheck={false} />
        <Button variant="primary" size="sm" type="submit" disabled={!path.trim() || path.trim() === folder}>Use</Button>
        {folder && <Button size="sm" type="button" onClick={() => void changeSession(id, { folder: '' }).then(() => onDone?.())}>None</Button>}
      </div>
      <p className="chat__where-facts">
        <span><Icon icon={shut ? ShieldCheck : ShieldOff} size="sm" /> {shut ? `Programs in a sandbox (${sandbox?.kind})` : 'No sandbox: programs ask first'}</span>
        <span><Icon icon={RotateCcw} size="sm" /> Changes can be undone, but not in folders that programs fill again, such as node_modules</span>
      </p>
      {sandbox?.can_set_up && !shut && <SetUpSandbox id={id} />}
    </form>
  )
}

/** How full the conversation is, as a ring, and the way to make it shorter. The details say the same in words: with them
    shown, the ring comes only when there is little room left. */
function Room({ detail, busy, canShorten }: { detail: SessionDetail; busy: boolean; canShorten: boolean }) {
  const { details } = useScreen()
  const { context, session: { id } } = detail
  const shortening = useReal((s) => Boolean(s.shortening[id]))
  const full = Math.min(100, Math.round((context.used / context.limit) * 100))
  if (shortening) return <Tip label="Making the conversation shorter"><span className="chat__ring"><Glyph name="task-running" busy /></span></Tip>
  if (details?.open && full < 70) return null
  return (
    <Menu side="top" align="end" items={[
      { kind: 'label', label: `${shortCount(context.used)} of ${shortCount(context.limit)} tokens` },
      { label: 'Make shorter', hint: context.auto ? `by itself at ${shortCount(context.compact_at)}` : undefined, disabled: busy || !canShorten, onSelect: () => void makeShorter(id) },
    ]} trigger={
      <button type="button" className="chat__ring" aria-label={`The conversation is ${full}% full`} title={`${full}% full`} style={{ '--ring': `${full * 3.6}deg` } as React.CSSProperties} data-full={full > 80 ? '' : undefined} />
    } />
  )
}

/** The message box of one session. What is in it (the words, the pictures, "Plan first") is kept under the session's
    name (data/drafts.ts), so it is there again after another session, a failed send or a page read again. */
export function Composer({ detail, answering, canShorten, onFolder }: { detail: SessionDetail; answering: boolean; canShorten: boolean; onFolder: () => void }) {
  const { session } = detail
  const { id, model } = session
  const tools = Boolean(detail.tools_told)
  const at = useControls(detail)
  const { program } = at
  const navigate = useNavigate()
  const [{ text, plan, pictures }, setSaid] = useDraft<Said>(placeOf(id), NOTHING)
  const setText = (next: string | ((was: string) => string)) => setSaid((s) => ({ ...s, text: typeof next === 'function' ? next(s.text) : next }))
  const setPictures = (next: (was: CorePicture[]) => CorePicture[]) => setSaid((s) => ({ ...s, pictures: next(s.pictures) }))
  const setPlan = (on: boolean) => setSaid((s) => ({ ...s, plan: on }))
  const input = useRef<HTMLTextAreaElement>(null)
  // Ready to be typed in, unless the person is in another window of the desktop.
  useEffect(() => { if (inFront(input.current)) input.current?.focus() }, [])
  // What the browser's marks put here was added to the words: the box is where the person goes on.
  const inserted = useInserted((s) => s[id])
  useEffect(() => { if (inserted) input.current?.focus() }, [inserted])
  // Dictation (DECISIONS V11): each finished sentence is put at the end of what is in the box; nothing is sent by it.
  const [dictating, setDictating] = useState<'off' | 'starting' | 'listening' | 'hearing' | 'waiting'>('off')
  const dictation = useRef<Dictation | null>(null)
  useHolds(() => (dictation.current ? 'recording' : null))
  // The last sentence dictated, when tidying took words out of it (V16): "As said" puts it back word for word.
  const [tidied, setTidied] = useState<Dictated | null>(null)
  const asSaid = () => {
    if (!tidied) return
    setText((t) => { const at = t.lastIndexOf(tidied.text); return at < 0 ? t : t.slice(0, at) + tidied.said + t.slice(at + tidied.text.length) })
    setTidied(null)
  }
  useEffect(() => () => dictation.current?.stop(), [])
  const dictate = () => {
    if (dictation.current) { dictation.current.stop(); dictation.current = null; setDictating('off'); return }
    dictation.current = new Dictation(
      (heard) => {
        setText((t) => (t.trim() ? `${t.trimEnd()} ${heard.text}` : heard.text))
        setTidied(heard.cut.length > 0 ? heard : null)
      },
      (state, why) => {
        if (state === 'closed') { dictation.current = null; setDictating('off'); if (why) toast(`Dictation stopped. ${why}`, undefined, 'task-failed') } else setDictating(state)
      },
      id,
    )
    void dictation.current.start()
  }
  // Pictures for the next message (DECISIONS L27): kept in the core as they are added, sent with the message.
  const [adding, setAdding] = useState(0)
  const picker = useRef<HTMLInputElement>(null)
  const addPictures = async (files: File[]) => {
    for (const file of files.filter((f) => f.type.startsWith('image/'))) {
      setAdding((n) => n + 1)
      try { const kept = await keepPicture(id, file); setPictures((p) => [...p, kept]) } catch (e) { toast(`The picture was not added. ${(e as Error).message}`, undefined, 'task-failed') }
      setAdding((n) => n - 1)
    }
  }
  // What was sent while the model worked, waiting to be said (DECISIONS L25).
  const queued = useReal((s) => s.open[id]?.queued) ?? []
  const send = async () => {
    // As it is this moment, not as it was last drawn: a second press finds an empty box.
    const said = draftOf(placeOf(id), NOTHING)
    const mine = said.text.trim()
    if (!mine || adding) return
    dropDraft(placeOf(id))
    setTidied(null)
    // "Plan first" is for the one message it was pressed for. While the model works, the message waits for its answer.
    const sent = await (answering ? queueMessage : say)(id, mine, said.plan && tools, said.pictures.map((p) => p.id))
    // Back under this session's name, wherever the person is by now, before what they typed since.
    if (!sent) setDraft<Said>(placeOf(id), NOTHING, (now) => ({ text: back(said.text, now.text), plan: said.plan || now.plan, pictures: [...said.pictures, ...now.pictures] }))
  }
  // Taken back, unsent: its words, pictures and "Plan first" go back in the box.
  const takeOut = async (q: string) => {
    const taken = await takeBack(id, q)
    if (!taken) return
    setSaid((s) => ({ text: under(s.text, taken.content), plan: s.plan || taken.plan, pictures: [...s.pictures, ...taken.pictures.filter((x) => !s.pictures.some((y) => y.id === x)).map((x) => ({ id: x, mime: '', size: 0 }))] }))
    input.current?.focus()
  }
  return (
    <div className="chat__input">
      {queued.length > 0 && (
        <ul className="chat__queued" aria-label="Waiting to be sent">
          {queued.map((q) => (
            <li key={q.id} className="chat__queued-item" data-held={q.held || undefined}>
              <span className="chat__queued-text">{q.content}</span>
              <span className="chat__queued-when">
                {q.now ? 'Sending now…' : q.held ? 'Waiting for you' : answering ? 'After this answer' : 'Next'}
                {q.pictures.length > 0 ? ` · ${q.pictures.length === 1 ? '1 picture' : `${q.pictures.length} pictures`}` : ''}
              </span>
              {!q.now && <Tip label={answering ? 'Stop the answer where it is, and send this' : 'Send it'}><Button size="sm" variant="ghost" onClick={() => void sendNow(id, q.id)}>Send now</Button></Tip>}
              {!q.now && <Tip label="Put it back in the box, unsent"><Button size="sm" variant="ghost" onClick={() => void takeOut(q.id)}>Take back</Button></Tip>}
            </li>
          ))}
        </ul>
      )}
      <ServersBar id={id} />
      {pictures.length > 0 && <SightNotice model={model} count={pictures.length} />}
      <form className="d-composer" onSubmit={(e) => { e.preventDefault(); void send() }}
        onDragOver={(e) => { if ([...e.dataTransfer.types].some((t) => t === 'Files' || t === DRAGGED)) e.preventDefault() }}
        onDrop={(e) => {
          // A file of Files (DECISIONS I8): a picture is given with the message; any other goes into the session's
          // folder, and the message names it (not for a program, which keeps its own).
          if ([...e.dataTransfer.types].includes(DRAGGED)) {
            e.preventDefault()
            let what: Dragged
            try { what = JSON.parse(e.dataTransfer.getData(DRAGGED)) as Dragged } catch { return }
            if (what.kind === 'file' && what.shown_as === 'image') {
              void fetch(fileUrl(what.where, what.path)).then((r) => r.blob()).then((b) => addPictures([new File([b], what.name, { type: b.type })]), () => toast(`${what.name} could not be read.`, undefined, 'task-failed'))
              return
            }
            if (program) return
            const session = useReal.getState().list?.find((s) => s.id === id)
            if (!session?.folder) { toast('This session has no folder: give it one behind “+”, and files dropped here go into it.', undefined, 'task-failed'); return }
            void moveTo(what, id, what.name, true).then(
              (moved) => { setText((t) => `${t.trimEnd()}${t.trim() ? ' ' : ''}${moved.entry.path}`); toast(`${what.name} put in the session's folder.`, undefined, 'task-done') },
              (err: Error) => toast(`${what.name} was not put in the session's folder. ${err.message}`, undefined, 'task-failed'),
            )
            return
          }
          const files = [...e.dataTransfer.files].filter((f) => f.type.startsWith('image/'))
          if (files.length) { e.preventDefault(); void addPictures(files) }
        }}>
        {(pictures.length > 0 || adding > 0) && (
          <div className="chat__pictures" aria-label="Pictures to send">
            {pictures.map((p) => (
              <span key={p.id} className="chat__picture">
                <img src={pictureUrl(id, p.id)} alt="A picture to send" />
                <Tip label="Take it away"><Button variant="ghost" size="sm" iconOnly aria-label="Take the picture away" onClick={() => setPictures((all) => all.filter((x) => x.id !== p.id))}><Icon icon={X} size="sm" /></Button></Tip>
              </span>
            ))}
            {adding > 0 && <span className="chat__picture chat__picture--adding"><Glyph name="task-running" busy /></span>}
          </div>
        )}
        <textarea ref={input} className="d-composer__input" rows={1} placeholder="Ask, or give a task" aria-label="Message" value={text} onChange={(e) => setText(e.target.value)}
          onPaste={(e) => { const files = [...e.clipboardData.files].filter((f) => f.type.startsWith('image/')); if (files.length) { if (!e.clipboardData.getData('text/plain').trim()) e.preventDefault(); void addPictures(files) } }}
          onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); void send() } }} />
        <div className="d-composer__bar">
          <Menu side="top" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="Add to the message"><Icon icon={Plus} /></Button>} items={[
            // Pictures go with the message, to a program too: Claude Code and OpenCode take them (DECISIONS L31).
            { label: 'Add a picture…', hint: 'or paste, or drop one', lead: <Icon icon={ImagePlus} size="sm" />, onSelect: () => picker.current?.click() },
            // A program keeps its own conversation and plans its own way.
            ...(program ? [] : [{ label: 'Plan first', hint: tools ? 'the steps, then one at a time' : 'tools are off', lead: <Icon icon={ListChecks} size="sm" />, checked: plan && tools, disabled: !tools, onSelect: () => setPlan(!plan) }]),
            { kind: 'sep' as const },
            { label: session.folder ? 'Another folder…' : 'Work in a folder…', lead: <Icon icon={FolderOpen} size="sm" />, disabled: answering, onSelect: onFolder },
            ...(at.character ? [{ kind: 'more' as const, label: 'Character', hint: at.character.label, lead: <Icon icon={UserRound} size="sm" />, items: at.character.items }] : []),
            ...(at.agents ? [{ kind: 'more' as const, label: 'Agents', hint: at.agents.label, lead: <Icon icon={Network} size="sm" />, items: at.agents.items }] : []),
          ]} />
          <input ref={picker} type="file" accept="image/png,image/jpeg,image/webp,image/gif" multiple hidden onChange={(e) => { void addPictures([...(e.target.files ?? [])]); e.target.value = '' }} />
          <span className="chat__chips">
            <Chip keep glyph={at.model.gone ? <span className="sess-gone"><Icon icon={TriangleAlert} size="sm" /></span> : at.model.icon ? <Icon icon={at.model.icon} size="sm" /> : <Glyph name={at.model.sign} busy={at.model.state === 'loading'} tone={at.model.state === 'loaded' ? 'live' : undefined} />} title={at.model.gone ?? (at.model.at ? `The model. ${at.model.goes}` : 'The model')} label={at.model.label} items={at.model.items} />
            {at.level && <Chip icon={at.level.icon} title="When it asks you" label={at.level.label} tone={`level-${at.level.value}`} items={at.level.items} />}
            {at.thinking && <Chip icon={Brain} title="Thinking" label={at.thinking.said} items={at.thinking.items} />}
            {plan && tools && !program && <button type="button" className="chat__chip" data-tone="set" aria-label="Plan first: on. Turn it off" title="Plan first: the steps, then one at a time" onClick={() => setPlan(false)}><Icon icon={ListChecks} size="sm" /><span className="chat__chip-label">Plan first</span><Icon icon={X} size="sm" /></button>}
            {at.character?.set && <Chip icon={UserRound} title="Character" label={at.character.label} items={at.character.items} />}
            {at.agents?.set && <Chip icon={Network} title="The model for tasks done apart" label={at.agents.label} items={at.agents.items} />}
          </span>
          <span className="d-composer__spacer" />
          {!program && <Room detail={detail} busy={answering} canShorten={canShorten} />}
          {tidied && text.includes(tidied.text) && <Tip label={`Taken out: ${tidied.cut.join(', ')}${tidied.by && tidied.by !== 'words' ? ` (tidied by ${tidied.by})` : ''}. Put the last sentence back as it was said.`}><Button variant="ghost" size="sm" onClick={asSaid}>As said</Button></Tip>}
          {dictating === 'waiting' && <Tip label="Write it down now"><Button variant="ghost" size="sm" onClick={() => dictation.current?.done()}>Done</Button></Tip>}
          <Tip label={dictating === 'off' ? 'Dictate' : 'Stop dictating'}>
            <Button variant="ghost" iconOnly pressed={dictating !== 'off'} aria-label={dictating === 'off' ? 'Dictate' : 'Stop dictating'} onClick={dictate}><Icon icon={dictating === 'off' ? Mic : dictating === 'starting' ? Loader : MicOff} size="sm" /></Button>
          </Tip>
          {!session.schedule_id && dictating === 'off' && <Tip label="Voice mode, in this session"><Button variant="ghost" iconOnly aria-label="Voice mode" onClick={() => navigate(`/voice/talk?session=${encodeURIComponent(id)}`)}><Icon icon={AudioLines} size="sm" /></Button></Tip>}
          {answering && text.trim() && <Tip label="Send when this answer ends"><Button variant="ghost" iconOnly aria-label="Send when this answer ends" type="submit" disabled={adding > 0}><Icon icon={ArrowUp} /></Button></Tip>}
          {answering
            ? <Tip label="Stop"><Button variant="primary" iconOnly aria-label="Stop" onClick={() => void stopAnswer(id)}><Icon icon={Square} size="sm" /></Button></Tip>
            : <Tip label="Send"><Button variant="primary" iconOnly aria-label="Send" type="submit" disabled={!text.trim() || adding > 0}><Icon icon={ArrowUp} /></Button></Tip>}
        </div>
      </form>
    </div>
  )
}

/** Above the box, while pictures wait in it for a model that cannot see (DECISIONS L37): what will happen to them. A
    model that sees describes them and the session's model is given its words; the vision part made for the model is
    offered where there is one; with no model here that sees, the one Demido suggests is offered. */
function SightNotice({ model, count }: { model: string; count: number }) {
  const local = useLocal((s) => s.list?.models)
  const providers = useProviders((s) => s.providers)
  const changed = useSight((s) => s.changed)
  const lending = useSight((s) => s.lending[model])
  const downloads = useDownloads((s) => s.list)
  const navigate = useNavigate()
  const sees = seesOf(model, local)
  const [seers, setSeers] = useState<Seers | null>(null)
  const [offer, setOffer] = useState<SightState | null>(null)
  useEffect(() => {
    if (sees !== false) return
    let alive = true
    readSeers(model).then((r) => { if (alive) setSeers(r) }, () => {})
    if (!model.includes('/')) readSight(model).then((r) => { if (alive) setOffer(r) }, () => {})
    return () => { alive = false }
  }, [model, sees, changed, providers])
  if (sees !== false || !seers) return null
  const name = modelName(model)
  const seer = seers.chosen ?? seers.seers[0]?.id
  const part = offer?.offer && offer.found?.part
  const getting = seers.offer && downloads.find((d) => d.repo === seers.offer![0] && (d.state === 'waiting' || d.state === 'downloading'))
  const going = lending && (lending.state === 'downloading' || lending.state === 'trying')
  return (
    <div className="chat__sight" role="status">
      <Icon icon={ImageIcon} size="sm" />
      <span className="chat__sight-text">
        {seer
          ? <>{name} cannot see. <strong>{seer}</strong> looks at {count > 1 ? 'the pictures' : 'the picture'} first and writes what it sees, every text in it copied; {name} is given its words.</>
          : getting
            ? <>{name} cannot see. Downloading {seerName(seers.offer![0])} to describe pictures: {getting.total ? `${Math.round((getting.done / getting.total) * 100)}%` : 'starting'}. Until it is here, {name} is only told a picture is there.</>
            : <>{name} cannot see, and no model on this computer does: it is only told a picture is there.{seers.offer ? <> {seerName(seers.offer[0])} ({shortSize(seers.offer[3])}) describes pictures well for models that cannot see.</> : null}</>}
        {going ? <> Its vision part is being {lending.state === 'trying' ? 'tried' : 'downloaded'}.</> : part ? <> Or {name} can see by itself, with the vision part made for {part.base.split('/').pop()} ({shortSize(part.file.size)}).</> : null}
      </span>
      {!going && part && <Button size="sm" variant="ghost" onClick={() => navigate(`/models?model=${encodeURIComponent(model)}`)}>See it…</Button>}
      {!going && part && <Button size="sm" onClick={() => void lendSight(model)}>Lend it</Button>}
      {!seer && !getting && seers.offer && <Button size="sm" onClick={() => void getSeer(seers.offer!)}>Download it</Button>}
    </div>
  )
}
