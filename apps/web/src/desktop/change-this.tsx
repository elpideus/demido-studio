/* "Change this" (DECISIONS I22): the person points at a part of the window and says what should change. A model makes
   the change in a session of its own, told where that part is written; the window shows it at once, with Undo. Esc, or
   pressing outside, stops pointing. */
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { create } from 'zustand'
import { SquareDashedMousePointer, X } from 'lucide-react'
import { pointed, untouched } from '@/app/swap'
import { useLocal } from '@/data/local-models'
import { chosenModels, useProviders } from '@/data/providers'
import { changeSession, newSession, say } from '@/data/real-sessions'
import { setting, toast } from '@/data/store'
import { Button, Icon, Select } from '@/ui'

export const usePointing = create<{ on: boolean }>(() => ({ on: false }))
export const startPointing = () => {
  if (untouched()) return toast("This is Demido's own window, at /demido/, which no change touches. Change it from the window at the usual address.")
  usePointing.setState({ on: true })
}

/** Opens a session: in front, in a window of its own on the desktop (the one that shows it already, if one does), or
    on its screen. */
export async function openSession(id: string) {
  if (setting<boolean>('appearance.desktop', true)) {
    const { open } = await import('./store')
    open(`/sessions/${encodeURIComponent(id)}`)
  } else window.location.hash = `#/sessions/${encodeURIComponent(id)}`
}

interface Picked { el: Element; rect: DOMRect; at: string[]; parts: string[]; what: string }

/** The element as the person sees it: its kind, and its name or its words. */
function what(el: Element): string {
  const tag = el.tagName.toLowerCase()
  const kind = ({ button: 'a button', a: 'a link', input: 'a field', textarea: 'a text box', select: 'a choice', img: 'a picture', ul: 'a list', ol: 'a list', li: 'an item of a list', table: 'a table', tr: 'a row', nav: 'a navigation', header: 'a header', section: 'a section', aside: 'a side panel', h1: 'a heading', h2: 'a heading', h3: 'a heading', p: 'a paragraph', label: 'a label' } as Record<string, string>)[tag] ?? `a ${tag}`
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

/** The message the session is given: the person's words first, as they wrote them, then where the part is. */
function brief(said: string, p: Picked) {
  const where = p.at.length ? `It is written at ${p.at[0]}${p.at.length > 1 ? `, inside what ${p.at.slice(1, 4).join(', ')} write` : ''}` : 'Demido could not tell where it is written'
  const drawn = p.parts.length ? `; it is drawn by ${p.parts.slice(0, 5).map(named).join(', inside ')}` : ''
  return `${said}\n\n(I pointed at this part of Demido's window: ${p.what}. ${where}${drawn}. Change Demido's own window for this, with find_in_window, read_window_file and change_window.)`
}

/** A model the change can be made with, and the thinking it can be asked for. */
interface Choice { id: string; label: string; thinking: string[]; off: string }

/** The person's models: on this computer, and those they chose elsewhere (as a session's own choice lists them). */
function useChoices(): Choice[] {
  const local = useLocal((s) => s.list?.models) ?? []
  const providers = useProviders((s) => s.providers)
  const program = (id: string) => id.startsWith('claude-code/') || id.startsWith('opencode/')
  return [
    ...local.map((m) => ({ id: m.id, label: m.id, thinking: m.thinking ?? [], off: 'Off' })),
    ...chosenModels(providers).map((r) => ({ id: r.id, label: `${r.name} · ${r.id.split('/')[0]}`, thinking: r.thinking, off: program(r.id) ? 'Default' : r.always_thinks ? 'Least' : 'Off' })),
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

function Card({ picked, onDone }: { picked: Picked; onDone: () => void }) {
  const [text, setText] = useState('')
  const [sending, setSending] = useState(false)
  const choices = useChoices()
  const [model, setModel] = useState(() => kept().model ?? '')
  const [thinking, setThinking] = useState(() => kept().thinking ?? 'off')
  // The kept model, while it is still one of the person's; else the first.
  const chosen = choices.find((c) => c.id === model) ?? choices[0]
  const levels = chosen?.thinking ?? []
  const think = thinking === 'off' || levels.includes(thinking) ? thinking : 'off'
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
    if (!said || sending || !chosen) return
    setSending(true)
    try {
      try { localStorage.setItem(KEPT, JSON.stringify({ model: chosen.id, thinking: think })) } catch { /* no storage: asked again next time */ }
      const id = await newSession(chosen.id)
      if (!id) return
      await changeSession(id, { title: `Change: ${said.length > 60 ? `${said.slice(0, 58)}…` : said}`, ...(think !== 'off' ? { thinking: think } : {}) })
      if (await say(id, brief(said, picked))) {
        onDone()
        // Its session, open: the person sees the model at work there, and says more if it is not right yet.
        void openSession(id)
      }
    } finally {
      setSending(false)
    }
  }
  return (
    <form ref={box} className="ct__card" style={{ left: place.left, top: place.top }} onSubmit={(e) => { e.preventDefault(); void send() }} data-ct="">
      <p className="ct__what">{picked.what}</p>
      {picked.at[0] && <p className="ct__where">{short(picked.at[0])}</p>}
      <textarea
        className="d-input ct__text"
        autoFocus
        rows={3}
        placeholder="What should change? “Move it to the bottom right”, “add a way to select them all”…"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); void send() } }}
      />
      {choices.length > 0 ? (
        <div className="ct__with">
          <Select label="The model that makes the change" value={chosen?.id ?? ''} onChange={(v) => setModel(v)} options={choices.map((c) => ({ value: c.id, label: c.label }))} />
          {levels.length > 0 && (
            <Select label="Thinking" value={think} onChange={(v) => setThinking(v)} options={[{ value: 'off', label: `Thinking: ${chosen?.off ?? 'Off'}` }, ...levels.map((l) => ({ value: l, label: `Thinking: ${l === 'on' ? 'On' : l}` }))]} />
          )}
        </div>
      ) : (
        <p className="ct__note">No model yet: download one in Models, or choose one in Providers.</p>
      )}
      <div className="ct__acts">
        <span className="ct__note">It opens in a session of its own, where you can say more. You can undo it.</span>
        <Button type="button" variant="ghost" onClick={onDone}>Cancel</Button>
        <Button type="submit" variant="primary" disabled={!text.trim() || sending || !chosen}>Change it</Button>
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
      setPicked({ el, rect: el.getBoundingClientRect(), at: p.at, parts: p.parts, what: what(el) })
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
