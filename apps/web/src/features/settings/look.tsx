/* The theme picker (DECISIONS I7, research note 45): Demido's own themes and those the person added, each drawn as a
   small desktop in its own shape and colours, from its own numbers; one press uses it. A theme is added from a file
   (its CSS only after a plain yes), saved as a file to share it or to start one's own, and removed; the desktop can be
   laid out as the theme in use lays out a fresh one. */
import { useEffect, useId, useRef, useState, type CSSProperties } from 'react'
import { Check, ClipboardCopy, Download, FileUp, LayoutGrid, Trash2 } from 'lucide-react'
import { coreSend } from '@/data/core'
import { useModelChoices } from '@/data/model-choices'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, ContextMenu, Dialog, Glyph, Icon, Select, type MenuEntry } from '@/ui'
import { arrange } from '@/desktop/store'
import { AuditShown, type Audit } from '@/desktop/audit'
import { BUILT_IN, checked, readAgain, readInstalled, themeById, useLook, type Theme, type ThemeSummary, demidoAt, LAYOUT, type DemidoAt } from '@/desktop/themes'
import { entries } from '@/desktop/entries'
import { useLight } from '@/desktop/tone'
import { DOCK, pin, pinned, unpin } from '@/desktop/pins'
import { useApps } from '@/data/apps'
import { called } from '@/data/model-names'

/* ───────── a theme, drawn ───────── */

/** The small desktop a theme makes: 960 by 600, its ground, its dock on its side, and the windows a fresh desktop opens
    with, at their snaps or shares, with its gaps, corners and title bars. In its own colours for the scheme in use. */
const W = 960
const H = 600
type Box = { x: number; y: number; w: number; h: number }
function drawn(t: Theme) {
  const l = t.layout ?? {}
  const g = l.gap ?? 8
  const d = l.dock?.size ?? 56
  const side = l.dock?.side ?? 'left'
  const upright = side === 'left' || side === 'right'
  const dock: Box = side === 'left' ? { x: g, y: g, w: d, h: H - 2 * g } : side === 'right' ? { x: W - g - d, y: g, w: d, h: H - 2 * g } : side === 'top' ? { x: g, y: g, w: W - 2 * g, h: d } : { x: g, y: H - g - d, w: W - 2 * g, h: d }
  const area: Box = side === 'left' ? { x: 2 * g + d, y: g, w: W - 3 * g - d, h: H - 2 * g } : side === 'right' ? { x: g, y: g, w: W - 3 * g - d, h: H - 2 * g } : side === 'top' ? { x: g, y: 2 * g + d, w: W - 2 * g, h: H - 3 * g - d } : { x: g, y: g, w: W - 2 * g, h: H - 3 * g - d }
  // As the desktop places them (store.ts: snapRect, shareRect), meeting the area's edges.
  const half = { w: (area.w - g) / 2, h: (area.h - g) / 2 }
  const snapBox = (s: string): Box => {
    const r = half.w + g
    const b = half.h + g
    const at: Record<string, Box> = {
      max: { x: 0, y: 0, w: area.w, h: area.h }, left: { x: 0, y: 0, w: half.w, h: area.h }, right: { x: r, y: 0, w: area.w - r, h: area.h },
      'top-left': { x: 0, y: 0, ...half }, 'top-right': { x: r, y: 0, w: area.w - r, h: half.h },
      'bottom-left': { x: 0, y: b, w: half.w, h: area.h - b }, 'bottom-right': { x: r, y: b, w: area.w - r, h: area.h - b },
    }
    return at[s] ?? at.max
  }
  const wins = (l.arrangement?.length ? l.arrangement : [{ path: '/sessions', snap: null, share: null }]).map((a) => {
    const b: Box = a.snap ? snapBox(a.snap) : a.share ? { x: a.share.x * (area.w + g), y: a.share.y * (area.h + g), w: a.share.w * (area.w + g) - g, h: a.share.h * (area.h + g) - g } : { x: area.w * 0.19, y: area.h * 0.08, w: area.w * 0.62, h: area.h * 0.78 }
    return { x: area.x + b.x, y: area.y + b.y, w: Math.max(40, b.w), h: Math.max(40, b.h) }
  })
  return { dock, upright, wins, radius: l.radius ?? 12, bar: l.bar?.height ?? 36, buttons: l.bar?.buttons ?? 'right', shadow: l.shadow ?? 'soft' }
}

function Miniature({ theme, light }: { theme: Theme; light: boolean }) {
  const t = checked(theme)
  const m = drawn(t)
  // Its own colours: its tokens for this scheme, over Demido's own (which the drawing takes by its scheme, as the theme in
  // use reaches only the page's root), for this drawing only.
  const own = { ...t.tokens?.any, ...(light ? t.tokens?.light : t.tokens?.dark) } as CSSProperties
  // Its entries, as many as its length holds after the brand and before the foot.
  const step = (m.upright ? m.dock.w : m.dock.h) * 0.62
  const items = Math.max(3, Math.min(9, Math.floor(((m.upright ? m.dock.h : m.dock.w) - step * 3) / step)))
  const r = Math.min(m.radius, 28)
  const blur = useId()
  return (
    <svg className="look__mini" viewBox={`0 0 ${W} ${H}`} style={own} data-theme={light ? 'light' : 'dark'} aria-hidden="true">
      <defs><filter id={blur} x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation={m.shadow === 'deep' ? 16 : 10} /></filter></defs>
      <rect width={W} height={H} style={{ fill: 'var(--d-color-bg-sunken)' }} />
      <rect {...m.dock} width={m.dock.w} height={m.dock.h} rx={r} style={{ fill: 'var(--d-color-bg-canvas)', stroke: 'var(--d-color-border-hairline)', strokeWidth: 2 }} />
      {Array.from({ length: items }, (_, i) => {
        const size = step * 0.7
        const cx = m.upright ? m.dock.x + m.dock.w / 2 - size / 2 : m.dock.x + m.dock.w / 2 - (items * step) / 2 + i * step + (step - size) / 2
        const cy = m.upright ? m.dock.y + step * 1.4 + i * step + (step - size) / 2 : m.dock.y + m.dock.h / 2 - size / 2
        return <rect key={i} x={cx} y={cy} width={size} height={size} rx={Math.min(r * 0.66, size / 3)} style={{ fill: i === 0 ? 'var(--d-color-bg-raised)' : 'var(--d-color-fill-hover, var(--d-color-bg-surface))' }} />
      })}
      {m.wins.map((w, i) => {
        const front = i === m.wins.length - 1
        const dots = [0, 1, 2].map((k) => (m.buttons === 'left' ? w.x + 22 + k * 22 : w.x + w.w - 22 - k * 22))
        const title = m.buttons === 'left' ? w.x + 22 + 3 * 22 + 6 : w.x + 18
        return (
          <g key={i}>
            {m.shadow !== 'none' && <rect x={w.x} y={w.y + (m.shadow === 'deep' ? 14 : 6)} width={w.w} height={w.h} rx={r} filter={`url(#${blur})`} style={{ fill: 'rgb(0 0 0 / 0.45)' }} />}
            <rect x={w.x} y={w.y} width={w.w} height={w.h} rx={r} style={{ fill: 'var(--d-color-bg-canvas)', stroke: front ? 'var(--d-color-border-default)' : 'var(--d-color-border-hairline)', strokeWidth: 2 }} />
            <line x1={w.x} x2={w.x + w.w} y1={w.y + m.bar} y2={w.y + m.bar} style={{ stroke: 'var(--d-color-border-hairline)', strokeWidth: 2 }} />
            <rect x={title} y={w.y + m.bar / 2 - 5} width={Math.min(140, w.w * 0.3)} height={10} rx={5} style={{ fill: front ? 'var(--d-color-text-secondary)' : 'var(--d-color-text-tertiary)', opacity: 0.6 }} />
            {dots.map((x, k) => <circle key={k} cx={x} cy={w.y + m.bar / 2} r={6} style={{ fill: 'var(--d-color-text-tertiary)', opacity: 0.7 }} />)}
            <rect x={w.x + 24} y={w.y + m.bar + 24} width={Math.min(260, w.w * 0.5)} height={14} rx={7} style={{ fill: 'var(--d-color-text-tertiary)', opacity: 0.35 }} />
            <rect x={w.x + 24} y={w.y + m.bar + 52} width={Math.min(180, w.w * 0.36)} height={14} rx={7} style={{ fill: 'var(--d-color-accent-base)', opacity: front ? 0.8 : 0.4 }} />
          </g>
        )
      })}
    </svg>
  )
}

/** One theme to choose: its drawing, its name, who made it, and what it does. */
function Card({ theme, on, light, by, onPick, ...rest }: { theme: Theme; on: boolean; light: boolean; by: string; onPick: () => void }) {
  const name = useId()
  const about = useId()
  return (
    <button type="button" role="radio" aria-checked={on} aria-labelledby={name} aria-describedby={about} className="look__card" data-on={on ? '' : undefined} onClick={onPick} {...rest}>
      <Miniature theme={theme} light={light} />
      <span className="look__name" id={name}>
        {theme.name}
        {on && <Icon icon={Check} size="sm" />}
      </span>
      <span id={about} className="look__words">
        <span className="look__by">{by}</span>
        {theme.description && <span className="look__about">{theme.description}</span>}
      </span>
    </button>
  )
}

/** The warning before a theme's CSS is used: what it can do, what Demido's code finds in it at once, and, on a press,
    what one of the person's models makes of it: on this computer, on a server of their own, or at a provider. */
function CssWarning({ asking, onClose, onAdd }: { asking: Read | null; onClose: () => void; onAdd: (theme: Theme, allowCss: boolean) => void }) {
  const choices = useModelChoices()
  const [model, setModel] = useState('')
  const [audit, setAudit] = useState<Audit | null>(null)
  const [waiting, setWaiting] = useState<AbortController | null>(null)
  const [problem, setProblem] = useState('')
  // Demido's own reading, as soon as the warning opens: no model is needed for it.
  useEffect(() => {
    setAudit(null)
    setProblem('')
    if (asking) void coreSend<Audit>('POST', '/themes/audit', { theme: asking.theme }).then(setAudit, (e: Error) => setProblem(e.message))
  }, [asking])
  useEffect(() => { if (!choices.some((c) => c.value === model) && choices[0]) setModel(choices[0].value) }, [choices, model])
  // Closed while a model is looking: it stops.
  useEffect(() => { if (!asking) waiting?.abort() }, [asking, waiting])
  const ask = async () => {
    if (!asking || !model) return
    const stop = new AbortController()
    setWaiting(stop)
    setProblem('')
    try {
      setAudit(await coreSend<Audit>('POST', '/themes/audit', { theme: asking.theme, model }, stop.signal))
    } catch (e) {
      if (!stop.signal.aborted) setProblem(`${model} could not look at it. ${(e as Error).message}`)
    } finally {
      setWaiting((w) => (w === stop ? null : w))
    }
  }
  const local = model && !model.includes('/')
  return (
    <Dialog wide open={asking !== null} onOpenChange={(o) => { if (!o) onClose() }} title={`“${asking?.theme.name ?? 'This theme'}” brings CSS of its own`}
      text={<>Its CSS can change how anything in Demido looks, the questions Demido asks before it acts among them: it could hide a warning, or dress Deny as Allow. It cannot reach the network or run anything. Use it only if you trust where {asking?.name ?? 'the file'} came from. Without it, the theme's colours and layout are still used.</>}
      actions={<>
        <Button variant="ghost" onClick={onClose}>Cancel</Button>
        <Button onClick={() => { const a = asking!; onClose(); onAdd(a.theme, true) }}>Use its CSS too</Button>
        <Button variant="primary" onClick={() => { const a = asking!; onClose(); onAdd(a.theme, false) }}>Without its CSS</Button>
      </>}>
      {audit && <AuditShown audit={audit} />}
      <div className="audit__ask">
        {choices.length ? (
          <>
            <Select label="The model to look at it" value={model} onChange={setModel} options={choices} />
            {waiting ? (
              <>
                <span className="audit__waiting"><Glyph name="task-running" busy size="1rem" />{called(model)} is reading it{local ? ': a model on this computer can take a minute' : ''}…</span>
                <Button size="sm" variant="ghost" onClick={() => waiting.abort()}>Stop</Button>
              </>
            ) : (
              <Button size="sm" onClick={() => void ask()}>{audit?.model ? 'Ask again' : 'Ask a model to look at it'}</Button>
            )}
          </>
        ) : (
          <span className="audit__none">No model to ask: get one in Models, or in Providers choose one or add a server of your own.</span>
        )}
      </div>
      {problem && <p className="audit__problem">{problem}</p>}
    </Dialog>
  )
}

/* ───────── the picker ───────── */

/** A theme file as read, before it is added: with CSS of its own, the person is asked first. */
interface Read { theme: Theme; name: string }

async function add(theme: Theme, allowCss: boolean) {
  try {
    const kept = await coreSend<ThemeSummary>('POST', '/themes', { theme, allow_css: allowCss })
    await readInstalled()
    setSetting('appearance.look', kept.id)
    await readAgain(kept.id)
    toast(`Using the theme “${kept.name}”${theme.css && !allowCss ? ', without its own CSS' : ''}. Choose another to go back.`)
  } catch (e) {
    toast(`The theme was not added. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/** Where Demido is on the desktop (DECISIONS I27): each layout drawn small, chosen with a press. */
const LAYOUTS: { id: DemidoAt; name: string; text: string }[] = [
  { id: 'dock', name: 'Dock', text: 'Demido at the top of the dock. A press opens a small window to ask in.' },
  { id: 'bar', name: 'Bar', text: 'The place to ask in the middle of the bar, the apps at its sides.' },
  { id: 'panel', name: 'Side panel', text: 'What Demido does and what waits for you, always at the side.' },
]
export function LayoutPicker() {
  const theme = useLook((s) => s.theme)
  const chosen = useSetting<string>(LAYOUT, 'theme')
  const now = demidoAt(theme, chosen)
  const own = demidoAt(theme, undefined)
  return (
    <div className="layouts" role="radiogroup" aria-label="Layout">
      {LAYOUTS.map((l) => (
        <button key={l.id} type="button" role="radio" aria-checked={now === l.id} className="layouts__one" onClick={() => setSetting(LAYOUT, l.id === own ? undefined : l.id)}>
          <span className="layouts__pic" data-kind={l.id} aria-hidden="true"><i /><i /><i /><b /></span>
          <span className="layouts__name">{l.name}{now === l.id && <Icon icon={Check} size="sm" />}</span>
          <small>{l.text}</small>
        </button>
      ))}
    </div>
  )
}

/** The apps on the dock: pressed, one is pinned. Their order is changed on the dock itself, by dragging. */
export function DockApps() {
  useApps((s) => s.list)
  const said = useSetting<string>(DOCK, '')
  const all = entries()
  const on = pinned(all, said)
  return (
    <div className="dockapps" role="group" aria-label="Apps on the dock">
      {all.map((e) => {
        const is = on.includes(e.key)
        return <button key={e.key} type="button" aria-pressed={is} onClick={() => (is ? unpin(all, said, e.key) : pin(all, said, e.key))}><Icon icon={e.icon} size="sm" /><span className="dockapps__name">{e.title}</span>{is && <Icon icon={Check} size="sm" />}</button>
      })}
    </div>
  )
}

export function ThemePicker() {
  const id = useSetting<string>('appearance.look', 'islands') || 'islands'
  const desktop = useSetting<boolean>('appearance.desktop', true)
  const installed = useLook((s) => s.installed)
  const inUse = useLook((s) => s.theme)
  const light = useLight()
  const [full, setFull] = useState<Record<string, Theme>>({})
  const [asking, setAsking] = useState<Read | null>(null)
  const file = useRef<HTMLInputElement>(null)

  useEffect(() => { void readInstalled() }, [])
  // The themes added are listed by their summaries; each is read whole once, to be drawn.
  useEffect(() => {
    for (const s of installed) {
      if (full[s.id]) continue
      void themeById(s.id).then((t) => { if (t) setFull((f) => ({ ...f, [s.id]: t })) })
    }
  }, [installed, full])

  const all: { theme: Theme; own: boolean; summary?: ThemeSummary }[] = [
    ...BUILT_IN.map((theme) => ({ theme, own: true })),
    ...installed.map((s) => ({ theme: full[s.id] ?? { format: 'demido-theme/1' as const, id: s.id, name: s.name, author: s.author, description: s.description }, own: false, summary: s })),
  ]
  const chosen = all.find((x) => x.theme.id === id)

  const pick = (t: Theme) => setSetting('appearance.look', t.id === 'islands' ? undefined : t.id)
  const readFile = async (f: File) => {
    let theme: Theme
    try {
      if (f.size > 256 * 1024) throw new Error('It is larger than a theme can be (256 KB).')
      theme = JSON.parse(await f.text()) as Theme
      if (theme?.format !== 'demido-theme/1') throw new Error('It is not a Demido theme: its "format" is not "demido-theme/1".')
    } catch (e) {
      toast(`${f.name} could not be read. ${(e as Error).message}`, undefined, 'task-failed')
      return
    }
    if (typeof theme.css === 'string' && theme.css.trim()) setAsking({ theme, name: f.name })
    else await add(theme, false)
  }
  const saveAs = (t: Theme) => {
    const { css_allowed: _allowed, has_css: _has, ...rest } = t
    const text = `${JSON.stringify({ ...rest, format: 'demido-theme/1', css: rest.css ?? undefined }, null, 2)}\n`
    const a = document.createElement('a')
    a.href = URL.createObjectURL(new Blob([text], { type: 'application/json' }))
    a.download = `${t.id}.demido-theme.json`
    a.click()
    setTimeout(() => URL.revokeObjectURL(a.href), 10_000)
  }
  const copy = (t: Theme) => {
    const { css_allowed: _allowed, has_css: _has, ...rest } = t
    void navigator.clipboard?.writeText(`${JSON.stringify(rest, null, 2)}\n`).then(() => toast(`“${t.name}” copied as a theme file. Paste it into a file ending in .json to change it.`), () => toast('The clipboard was not reachable from this window.', undefined, 'task-failed'))
  }
  const remove = async (s: ThemeSummary) => {
    try {
      await coreSend('DELETE', `/themes/${encodeURIComponent(s.id)}`)
      if (id === s.id) setSetting('appearance.look', undefined)
      setFull(({ [s.id]: _gone, ...rest }) => rest)
      await readInstalled()
      toast(`The theme “${s.name}” was removed.`)
    } catch (e) {
      toast(`The theme was not removed. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const arrangement = inUse.layout?.arrangement ?? []

  return (
    <div className="look">
      <div className="look__grid" role="radiogroup" aria-label="Theme">
        {all.map(({ theme, own, summary }) => {
          const on = theme.id === id
          const menu: MenuEntry[] = [
            { label: 'Use it', disabled: on, onSelect: () => pick(theme) },
            { label: 'Save as a file', onSelect: () => saveAs(theme) },
            { label: 'Copy as a theme file', onSelect: () => copy(theme) },
            ...(summary ? [{ kind: 'sep' as const }, { label: 'Remove', danger: true, onSelect: () => void remove(summary) }] : []),
          ]
          return (
            <ContextMenu key={theme.id} items={menu}>
              <Card theme={theme} on={on} light={light} by={`${own ? "Demido's own" : `Added${summary?.author ? ` · ${summary.author}` : ''}`}${summary?.has_css ? (summary.css_allowed ? ' · its own CSS' : ' · its own CSS, not used: add the file again to allow it') : ''}`} onPick={() => pick(theme)} />
            </ContextMenu>
          )
        })}
      </div>
      <div className="look__acts">
        <input ref={file} type="file" accept=".json,application/json" hidden onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) void readFile(f) }} />
        <Button size="sm" onClick={() => file.current?.click()}><Icon icon={FileUp} size="sm" />Add a theme file</Button>
        {chosen && <Button size="sm" variant="ghost" onClick={() => saveAs(chosen.theme)}><Icon icon={Download} size="sm" />Save “{chosen.theme.name}” as a file</Button>}
        {chosen && <Button size="sm" variant="ghost" onClick={() => copy(chosen.theme)}><Icon icon={ClipboardCopy} size="sm" />Copy it</Button>}
        {desktop && arrangement.length > 0 && <Button size="sm" variant="ghost" onClick={() => arrange(arrangement)}><Icon icon={LayoutGrid} size="sm" />Lay out the desktop as it does</Button>}
        {chosen?.summary && <Button size="sm" variant="ghost" onClick={() => void remove(chosen.summary!)}><Icon icon={Trash2} size="sm" />Remove it</Button>}
      </div>
      <CssWarning asking={asking} onClose={() => setAsking(null)} onAdd={(theme, allowCss) => void add(theme, allowCss)} />
    </div>
  )
}
