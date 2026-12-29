/* "Change this" (DECISIONS I22, L31): the person points at a part of the window and says what should change, with a
   picture of that part and any they add. A model makes the change in a session of its own, or in one they choose, told
   where that part is written; the window shows it at once, with Undo. Esc, or pressing outside, stops pointing. */
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { create } from 'zustand'
import { ImagePlus, SquareDashedMousePointer, X } from 'lucide-react'
import { pointed, untouched } from '@/app/swap'
import { useLocal } from '@/data/local-models'
import { dropDraft, useDraft } from '@/data/drafts'
import { chosenModels, runsOn, useChosenModels, useProviders } from '@/data/providers'
import { changeSession, keepPicture, newSession, queueMessage, readSessions, say, useReal } from '@/data/real-sessions'
import { setting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, Glyph, Icon, Select, Tip } from '@/ui'
import { isSend } from '@/ui/keys'
import { open } from './store'

export const usePointing = create<{ on: boolean }>(() => ({ on: false }))
export const startPointing = () => {
  if (untouched()) return toast("This is Demido's own window, at /demido/, which no change touches. Change it from the window at the usual address.")
  usePointing.setState({ on: true })
}

/** Opens a session: in front, in a window of its own on the desktop (the one that shows it already, if one does), or
    on its screen. */
export async function openSession(id: string) {
  if (setting<boolean>('appearance.desktop', true)) {
    open(`/sessions/${encodeURIComponent(id)}`)
  } else window.location.hash = `#/sessions/${encodeURIComponent(id)}`
}

/** `what`: as the person is shown it. `kind`: what the model is told of it, without the words on the screen, which may be
    anyone's: a mail's subject, a file's name. */
interface Picked { el: Element; rect: DOMRect; at: string[]; parts: string[]; what: string; kind: string }

/** What kind of thing an element is, in words. */
function kindOf(el: Element): string {
  const tag = el.tagName.toLowerCase()
  return ({ button: 'a button', a: 'a link', input: 'a field', textarea: 'a text box', select: 'a choice', img: 'a picture', ul: 'a list', ol: 'a list', li: 'an item of a list', table: 'a table', tr: 'a row', nav: 'a navigation', header: 'a header', section: 'a section', aside: 'a side panel', h1: 'a heading', h2: 'a heading', h3: 'a heading', p: 'a paragraph', label: 'a label' } as Record<string, string>)[tag] ?? `a ${tag}`
}

/** The element as the person sees it: its kind, and its name or its words. */
function what(el: Element): string {
  const kind = kindOf(el)
  const name = el.getAttribute('aria-label') ?? el.getAttribute('title') ?? (el instanceof HTMLInputElement ? el.placeholder : '') ?? ''
  // As it reads on screen (`innerText`): the words of its parts apart, not run together.
  const words = (name || (el instanceof HTMLElement ? el.innerText : el.textContent) || '').replace(/\s+/g, ' ').trim()
  return words ? `${kind}, “${words.length > 80 ? `${words.slice(0, 78)}…` : words}”` : kind
}

const short = (p: string) => p.replace(/^src\//, '')
const named = (key: string) => {
  const [file, name] = key.split('#')
  return `${name === 'default' ? 'the component' : name} (${file})`
}

/** The message the session is given: the person's words first, as they wrote them, then where the part is, and
    what the first picture is when it is of that part. */
function brief(said: string, p: Picked, pictured: boolean) {
  const where = p.at.length ? `It is written at ${p.at[0]}${p.at.length > 1 ? `, inside what ${p.at.slice(1, 4).join(', ')} write` : ''}` : 'Demido could not tell where it is written'
  const drawn = p.parts.length ? `; it is drawn by ${p.parts.slice(0, 5).map(named).join(', inside ')}` : ''
  const shown = pictured ? ' The first picture shows it, outlined in red, in the window it is in.' : ''
  return `${said}\n\n(I pointed at this part of Demido's window: ${p.kind}. ${where}${drawn}.${shown} Change Demido's own window for this, with find_in_window, read_window_file and change_window.)`
}

/** A picture of the part pointed at (research note 51): the window it is in, drawn by the page itself
    (modern-screenshot, loaded only now), with the part outlined, so a model sees both what and where. The part alone
    when it is in no window. Drawn at the window's own size in CSS pixels: a PNG of some tens of KB. */
async function pictureOf(el: Element): Promise<Blob | null> {
  const around = el.closest('.win') ?? el
  const { domToCanvas } = await import('modern-screenshot')
  // Drawn with its own background (the library's `backgroundColor` would take the place of the window's own), then
  // laid on Demido's canvas colour, so that a window a theme made see-through still gives a picture a model can read.
  const drawn = await domToCanvas(around, { scale: 1, filter: (n) => !(n instanceof Element && n.closest('[data-ct]')) })
  const canvas = document.createElement('canvas')
  canvas.width = drawn.width
  canvas.height = drawn.height
  const g = canvas.getContext('2d')
  if (!g) return null
  g.fillStyle = getComputedStyle(document.documentElement).getPropertyValue('--d-color-bg-canvas').trim() || '#141414'
  g.fillRect(0, 0, canvas.width, canvas.height)
  g.drawImage(drawn, 0, 0)
  if (around !== el) {
    const a = around.getBoundingClientRect()
    const r = el.getBoundingClientRect()
    g.lineWidth = 3
    g.strokeStyle = '#ff3b30'
    g.strokeRect(r.left - a.left - 2, r.top - a.top - 2, r.width + 4, r.height + 4)
  }
  return await new Promise((done) => canvas.toBlob(done, 'image/png'))
}

/** A picture to send: kept in the window until the message goes, then given to its session. */
interface Given { blob: Blob; url: string; ofThePart: boolean }
const given = (blob: Blob, ofThePart = false): Given => ({ blob, url: URL.createObjectURL(blob), ofThePart })

/** A model the change can be made with, the thinking it can be asked for, and whether it reads pictures (`null`: not
    known, a model on this computer never loaded, or OpenCode's). */
export interface Choice { id: string; label: string; thinking: string[]; off: string; pictures: boolean | null }

/** The person's models: on this computer, on servers of their own, and those they chose elsewhere (as a session's own choice lists them). */
export function useChoices(): Choice[] {
  const local = useLocal((s) => s.list?.models) ?? []
  const others = useChosenModels()
  const program = (id: string) => id.startsWith('claude-code/') || id.startsWith('opencode/')
  return [
    ...local.map((m) => ({ id: m.id, label: m.id, thinking: m.thinking ?? [], off: 'Off', pictures: m.takes ? m.takes.includes('images') : null })),
    ...others.map((r) => ({
      id: r.id, label: `${r.name} · ${r.server ? runsOn(r) : r.id.split('/')[0]}`, thinking: r.thinking, off: program(r.id) ? 'Default' : r.always_thinks ? 'Least' : 'Off',
      pictures: r.takes.includes('images') ? true : r.id.startsWith('opencode/') || r.unknown?.includes('images') ? null : false,
    })),
  ]
}

/** The model and thinking the last change was asked with, kept in this browser: the next starts with them. */
const KEPT = 'demido.changeThis'
const kept = (): { model?: string; thinking?: string } => {
  try { return JSON.parse(localStorage.getItem(KEPT) ?? '{}') as { model?: string; thinking?: string } } catch { return {} }
}

/** The model and thinking a change is made with when nothing is asked: the last chosen here, while it is still one of
    the person's (else none, and the session's own default). */
export function rememberedChoice(): { model?: string; thinking?: string } {
  const k = kept()
  const local = useLocal.getState().list?.models ?? []
  const remote = chosenModels(useProviders.getState().providers)
  const found = local.find((m) => m.id === k.model)?.thinking ?? remote.find((r) => r.id === k.model)?.thinking
  if (!found) return {}
  return { model: k.model, thinking: k.thinking && found.includes(k.thinking) ? k.thinking : undefined }
}

/** The sessions a change can go to besides a new one: the person's own, newest first, not a schedule's. */
function useSessions() {
  const list = useReal((s) => s.list)
  useEffect(() => { if (!list) void readSessions() }, [list])
  return (list ?? []).filter((s) => !s.schedule_id).sort((a, b) => b.updated_at - a.updated_at).slice(0, 20)
}

/** The name what is asked is kept under while it is written. */
const WANTED = 'change-this'

function Card({ picked, onDone }: { picked: Picked; onDone: () => void }) {
  // Kept when the card is closed, or the page read again, until it is sent.
  const [text, setText] = useDraft(WANTED, '')
  const [sending, setSending] = useState(false)
  /** The session this card started already. */
  const started = useRef<string | null>(null)
  const choices = useChoices()
  const sessions = useSessions()
  const [model, setModel] = useState(() => kept().model ?? '')
  const [thinking, setThinking] = useState(() => kept().thinking ?? 'off')
  // Where the change is asked: a new session of its own (I22), or one the person has.
  const [where, setWhere] = useState('new')
  const into = sessions.find((s) => s.id === where)
  // The kept model, while it is still one of the person's; else the first.
  const chosen = choices.find((c) => c.id === model) ?? choices[0]
  const levels = chosen?.thinking ?? []
  const think = thinking === 'off' || levels.includes(thinking) ? thinking : 'off'
  // Whether the model the change goes to reads pictures: the chosen one, or the session's.
  const reads = into ? (choices.find((c) => c.id === into.model)?.pictures ?? null) : (chosen?.pictures ?? null)
  // Pictures: of the part, drawn as the card opens, and any the person adds (a button, pasted, dropped).
  const [pictures, setPictures] = useState<Given[]>([])
  const [drawing, setDrawing] = useState(true)
  const picker = useRef<HTMLInputElement>(null)
  useEffect(() => {
    let gone = false
    pictureOf(picked.el).then(
      (blob) => { if (!gone && blob) setPictures((p) => [given(blob, true), ...p]) },
      () => { /* not drawn: the words and where it is written go alone */ },
    ).finally(() => { if (!gone) setDrawing(false) })
    return () => { gone = true }
  }, [picked])
  // Their addresses are let go of when the card closes, not before.
  const made = useRef<string[]>([])
  useEffect(() => { made.current = [...new Set([...made.current, ...pictures.map((p) => p.url)])] }, [pictures])
  useEffect(() => () => made.current.forEach((url) => URL.revokeObjectURL(url)), [])
  const add = (files: File[]) => {
    const kinds = ['image/png', 'image/jpeg', 'image/webp', 'image/gif']
    const fit = files.filter((f) => kinds.includes(f.type))
    if (fit.length < files.length) toast('Only a PNG, JPEG, WebP or GIF picture can be given here.', undefined, 'task-failed')
    setPictures((p) => [...p, ...fit.map((f) => given(f))])
  }
  // A model known not to read pictures is sent none: the core would refuse the message (L27).
  const sendable = reads === false ? [] : pictures
  const box = useRef<HTMLFormElement>(null)
  const [place, setPlace] = useState<{ left: number; top: number }>({ left: 0, top: 0 })
  useLayoutEffect(() => {
    const card = box.current?.getBoundingClientRect()
    const w = card?.width ?? 360
    const h = card?.height ?? 180
    const r = picked.rect
    const below = r.bottom + 10 + h < window.innerHeight
    const top = below ? r.bottom + 10 : Math.max(10, r.top - h - 10)
    const left = Math.min(Math.max(10, r.left), window.innerWidth - w - 10)
    setPlace({ left, top })
  }, [picked])
  const send = async () => {
    const said = text.trim()
    if (!said || sending || (!into && !chosen)) return
    setSending(true)
    try {
      // Made for this before, when the message could not be sent: it goes there, not into another.
      const again = started.current
      let id = into?.id ?? again ?? undefined
      if (!id) {
        try { localStorage.setItem(KEPT, JSON.stringify({ model: chosen!.id, thinking: think })) } catch { /* no storage: asked again next time */ }
        id = (await newSession(chosen!.id)) ?? undefined
        if (!id) return
        started.current = id
      }
      if (!into) await changeSession(id, { title: `Change: ${said.length > 60 ? `${said.slice(0, 58)}…` : said}`, ...(again ? { model: chosen!.id, thinking: think } : think !== 'off' ? { thinking: think } : {}) })
      // The pictures are given to the session first, then go with the message by their names.
      const kept: string[] = []
      for (const p of sendable) {
        try { kept.push((await keepPicture(id, p.blob)).id) } catch (e) { toast(`Not sent: a picture was refused. ${(e as Error).message}`, undefined, 'task-failed'); return }
      }
      const message = brief(said, picked, sendable[0]?.ofThePart === true)
      // A session that is answering takes it after its answer, as anything sent while it works (L25).
      const sent = into ? await queueMessage(id, message, false, kept) : await say(id, message, false, kept)
      if (sent) {
        dropDraft(WANTED)
        onDone()
        // Its session, open: the person sees the model at work there, and says more if it is not right yet.
        void openSession(id)
      }
    } finally {
      setSending(false)
    }
  }
  return (
    <form ref={box} className="ct__card" style={{ left: place.left, top: place.top }} onSubmit={(e) => { e.preventDefault(); void send() }} data-ct=""
      onDragOver={(e) => { if ([...e.dataTransfer.types].includes('Files')) e.preventDefault() }}
      onDrop={(e) => { const files = [...e.dataTransfer.files]; if (files.length) { e.preventDefault(); add(files) } }}>
      <p className="ct__what">{picked.what}</p>
      {picked.at[0] && <p className="ct__where">{short(picked.at[0])}</p>}
      <textarea
        className="d-input ct__text"
        autoFocus
        rows={3}
        placeholder="What should change? “Move it to the bottom right”, “add a way to select them all”…"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onPaste={(e) => { const files = [...e.clipboardData.files]; if (files.length) { if (!e.clipboardData.getData('text/plain').trim()) e.preventDefault(); add(files) } }}
        onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); void send() } }}
      />
      <div className="chat__pictures ct__pictures" aria-label="Pictures to send">
        {drawing && <span className="chat__picture chat__picture--adding" title="Drawing a picture of it"><Glyph name="task-running" busy /></span>}
        {pictures.map((p) => (
          <span key={p.url} className="chat__picture">
            <img src={p.url} alt={p.ofThePart ? 'A picture of the part, outlined' : 'A picture you added'} />
            <Tip label={p.ofThePart ? 'Send it without this picture' : 'Take it away'}><Button variant="ghost" size="sm" iconOnly aria-label="Take the picture away" onClick={() => setPictures(pictures.filter((x) => x !== p))}><Icon icon={X} size="sm" /></Button></Tip>
          </span>
        ))}
        <Tip label="Add a picture: or paste or drop one here"><Button variant="ghost" size="sm" iconOnly aria-label="Add a picture" onClick={() => picker.current?.click()}><Icon icon={ImagePlus} size="sm" /></Button></Tip>
        <input ref={picker} type="file" accept="image/png,image/jpeg,image/webp,image/gif" multiple hidden onChange={(e) => { add([...(e.target.files ?? [])]); e.target.value = '' }} />
      </div>
      {reads === false && pictures.length > 0 && <p className="ct__note">{into ? 'That session’s model' : 'This model'} does not read pictures: they are left out.</p>}
      <Select label="Where" value={where} onChange={(v) => setWhere(v)} options={[{ value: 'new', label: 'In a new session' }, ...sessions.map((s) => ({ value: s.id, label: `In “${s.title.length > 48 ? `${s.title.slice(0, 46)}…` : s.title}”` }))]} />
      {into ? (
        <p className="ct__note">With that session’s model, {into.model}.</p>
      ) : choices.length > 0 ? (
        <div className="ct__with">
          <Select label="The model that makes the change" value={chosen?.id ?? ''} onChange={(v) => setModel(v)} options={choices.map((c) => ({ value: c.id, label: c.label }))} />
          {levels.length > 0 && (
            <Select label="Thinking" value={think} onChange={(v) => setThinking(v)} options={[{ value: 'off', label: `Thinking: ${chosen?.off ?? 'Off'}` }, ...levels.map((l) => ({ value: l, label: `Thinking: ${l === 'on' ? 'On' : l}` }))]} />
          )}
        </div>
      ) : (
        <p className="ct__note">No model yet: get one in Models, or in Providers choose one or add a server of your own.</p>
      )}
      <div className="ct__acts">
        <span className="ct__note">{into ? 'It goes on in that session, where you can say more.' : 'It opens in a session of its own, where you can say more.'} You can undo it.</span>
        <Button type="button" variant="ghost" onClick={onDone}>Cancel</Button>
        <Button type="submit" variant="primary" disabled={!text.trim() || sending || drawing || (!into && !chosen)}>Change it</Button>
      </div>
    </form>
  )
}

/** The layer over the whole window while the person points. */
export function ChangeThis() {
  const on = usePointing((s) => s.on)
  const [hover, setHover] = useState<{ rect: DOMRect; at: string | null } | null>(null)
  const [picked, setPicked] = useState<Picked | null>(null)
  const stop = () => {
    usePointing.setState({ on: false })
    setPicked(null)
    setHover(null)
  }
  useEffect(() => {
    if (!on) return
    const ours = (t: EventTarget | null) => t instanceof Element && t.closest('[data-ct]')
    const under = (x: number, y: number) => {
      const el = document.elementFromPoint(x, y)
      if (!el || ours(el)) return null
      const marked = el.closest('[data-d]') ?? el
      // Inside a button or a link, the button or link: what the person sees as one thing.
      const control = el.closest('button, a[href], [role="button"], [role="tab"], [role="menuitem"], [role="option"], input, select, textarea, summary, label')
      return control && control.contains(marked) ? control : marked
    }
    const move = (e: PointerEvent) => {
      if (picked) return
      const el = under(e.clientX, e.clientY)
      setHover(el ? { rect: el.getBoundingClientRect(), at: pointed(el).at[0] ?? null } : null)
    }
    const hold = (e: Event) => {
      if (ours(e.target)) return
      e.preventDefault()
      e.stopPropagation()
    }
    const press = (e: MouseEvent) => {
      if (ours(e.target)) return
      e.preventDefault()
      e.stopPropagation()
      if (picked) return setPicked(null)
      const el = under(e.clientX, e.clientY)
      if (!el) return
      const p = pointed(el)
      setPicked({ el, rect: el.getBoundingClientRect(), at: p.at, parts: p.parts, what: what(el), kind: kindOf(el) })
    }
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      e.preventDefault()
      e.stopPropagation()
      if (picked) setPicked(null)
      else stop()
    }
    window.addEventListener('pointermove', move, true)
    for (const kind of ['pointerdown', 'mousedown', 'mouseup', 'pointerup', 'dblclick', 'contextmenu']) window.addEventListener(kind, hold, true)
    window.addEventListener('click', press, true)
    window.addEventListener('keydown', key, true)
    return () => {
      window.removeEventListener('pointermove', move, true)
      for (const kind of ['pointerdown', 'mousedown', 'mouseup', 'pointerup', 'dblclick', 'contextmenu']) window.removeEventListener(kind, hold, true)
      window.removeEventListener('click', press, true)
      window.removeEventListener('keydown', key, true)
    }
  }, [on, picked])
  if (!on) return null
  const box = picked?.rect ?? hover?.rect
  return (
    <div className="ct" aria-live="polite">
      <div className="ct__bar" data-ct="">
        <Icon icon={SquareDashedMousePointer} size="sm" />
        <span>{picked ? 'Say what should change' : 'Point at what you want to change'}</span>
        <kbd>Esc</kbd>
        <Button size="sm" variant="ghost" iconOnly aria-label="Stop pointing" onClick={stop}><Icon icon={X} size="sm" /></Button>
      </div>
      {box && <div className="ct__box" data-picked={picked ? '' : undefined} style={{ left: box.left - 3, top: box.top - 3, width: box.width + 6, height: box.height + 6 }} />}
      {!picked && hover?.at && <span className="ct__tag" style={{ left: Math.max(6, hover.rect.left), top: hover.rect.top > 28 ? hover.rect.top - 26 : hover.rect.bottom + 6 }}>{short(hover.at)}</span>}
      {picked && <Card picked={picked} onDone={stop} />}
    </div>
  )
}
