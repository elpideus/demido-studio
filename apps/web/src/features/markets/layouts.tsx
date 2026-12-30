/* Saved layouts (M30): what the chart is, under a name. Saved by itself a moment after it changes while one is open, as
   TradingView does; and the menu in the head to open one, save, rename and delete. */
import { useEffect, useRef, useState, type RefObject } from 'react'
import { Copy, LayoutGrid, Pencil, Save, Trash2 } from 'lucide-react'
import { coreSend } from '@/data/core'
import { known, readNow, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Menu, type MenuEntry } from '@/ui'
import { shortTime } from '@/ui/format'
import { mended, type Drawn, type Old } from './drawings'
import { DRAWINGS_KEY, LAYOUT_KEY, OLD_DRAWINGS_KEY, readCandles, store, stored, type Kept, type Layout } from './kept'

/** A layout as any version of Demido kept it. */
type Older = Partial<Kept> & { on?: string[] }

const NO_LAYOUTS: Layout[] = []
const timesOf = (symbol: string, interval: number, whole: boolean) => readCandles(symbol, interval, whole).then((d) => d.candles.map((c) => c.t))
const lostDrawings = (n: number) => { if (n) toast(`${n === 1 ? 'A drawing' : `${n} drawings`} made before this version could not be kept: ${n === 1 ? 'it did' : 'they did'} not say which candles ${n === 1 ? 'it was' : 'they were'} on. New ones stay where you draw them.`) }

/** `now`: what the chart is. `put` makes the chart what a layout says. */
export function useLayouts(now: Kept, { cameFor, setDrawingsNow, put }: { cameFor: RefObject<boolean>; setDrawingsNow: (how: (was: Record<string, Drawn[]>) => Record<string, Drawn[]>) => void; put: (k: Older, drawn: Record<string, Drawn[]> | null) => void }) {
  const { data: saved } = useRead<Layout[]>('/markets/layouts')
  const list = saved ?? NO_LAYOUTS
  const [id, setId] = useState<string | null>(() => stored<string | null>(LAYOUT_KEY, null))
  const [saving, setSaving] = useState(false)
  const current = list.find((l) => l.id === id) ?? null
  const read = () => readNow('/markets/layouts')
  /** The one that is open, for an answer that comes later. */
  const openNow = useRef(id)
  const setOpen = (to: string | null) => { openNow.current = to; setId(to); store(LAYOUT_KEY, to) }
  const shot = JSON.stringify(now)
  const applied = useRef<string | null>(null)
  /** Saves what was changed and is not saved yet. */
  const unsaved = useRef<(() => void) | null>(null)
  const keep = async (as: string | undefined, name: string, quiet = false) => {
    setSaving(true)
    const from = openNow.current
    try {
      const l = await coreSend<Layout>('PUT', '/markets/layouts', { id: as, name, layout: now })
      // Another one was opened meanwhile: the chart is that one's now.
      if (openNow.current === from) { applied.current = shot; setOpen(l.id) }
      await read()
      if (!quiet) toast(`Layout saved: ${l.name}.`, undefined, 'task-done')
      return true
    } catch (e) { toast(`Not saved. ${(e as Error).message}`, undefined, 'task-failed'); return false } finally { setSaving(false) }
  }
  useEffect(() => {
    if (!current || applied.current === shot) { unsaved.current = null; return }
    if (applied.current == null) { applied.current = shot; return }
    unsaved.current = () => { unsaved.current = null; void keep(current.id, current.name, true) }
    const timer = window.setTimeout(() => unsaved.current?.(), 1500)
    return () => window.clearTimeout(timer)
  }, [shot, current?.id])
  // A change made just before Markets is closed is saved too.
  useEffect(() => {
    const last = () => unsaved.current?.()
    window.addEventListener('pagehide', last)
    return () => { window.removeEventListener('pagehide', last); last() }
  }, [])
  const openings = useRef(0)
  const open = async (l: Layout) => {
    // What was changed in the layout before this one is saved in that one first.
    if (l.id !== id) unsaved.current?.()
    const mine = ++openings.current
    const { drawings, ...k } = l.layout as Omit<Older, 'drawings'> & { drawings?: Old }
    let drawn: Record<string, Drawn[]> | null = null
    if (drawings) {
      try {
        const got = await mended(drawings, k, timesOf)
        if (openings.current !== mine) return
        drawn = got.drawn
        lostDrawings(got.lost)
      } catch (e) { if (openings.current === mine) toast(`The layout was not opened: its drawings need its candles. ${(e as Error).message}`, undefined, 'task-failed'); return }
    }
    put(k, drawn)
    applied.current = JSON.stringify({ ...now, ...(l.layout as object) })
    setOpen(l.id)
  }
  // Markets opens as the layout that was open is now: it may have been changed in another window since. Not when the person
  // did something with the chart before that was known.
  const shotNow = useRef(shot)
  shotNow.current = shot
  useEffect(() => {
    void read().then(() => {
      const kept = known<Layout[]>('/markets/layouts')?.find((l) => l.id === id)
      if (kept && !cameFor.current && shotNow.current === shot) void open(kept)
    })
    // Once, as Markets opens.
  }, [])
  // The drawings of this browser from before they were kept by time: mended once, by the layout that was open.
  const mending = useRef(false)
  useEffect(() => {
    if (!saved || mending.current) return
    const old = stored<Old | null>(OLD_DRAWINGS_KEY, null)
    if (!old) return
    mending.current = true
    mended(old, (current?.layout as Partial<Kept> | undefined) ?? null, timesOf).then(({ drawn, lost }) => {
      setDrawingsNow((was) => { const all = { ...drawn, ...was }; store(DRAWINGS_KEY, all); return all })
      store(OLD_DRAWINGS_KEY, null)
      lostDrawings(lost)
    }, () => { mending.current = false })
  }, [saved])

  return {
    list, current, saving, open,
    /** In place of the open one, or as a new one with this name. */
    save: (name: string | null) => (name == null && current ? keep(current.id, current.name) : keep(undefined, name ?? 'My layout')),
    rename: (l: Layout, name: string): Promise<boolean> => (l.id === current?.id ? keep(l.id, name) : coreSend('PUT', '/markets/layouts', { id: l.id, name, layout: l.layout }).then(() => { void read(); return true }, (e: Error) => { toast(`Not renamed. ${e.message}`, undefined, 'task-failed'); return false })),
    remove: (l: Layout) => coreSend('DELETE', `/markets/layouts/${l.id}`).then(() => {
      if (l.id === id) { setOpen(null); applied.current = null }
      void read()
      toast(`Deleted the layout ${l.name}.`)
    }, (e: Error) => toast(`Not deleted. ${e.message}`, undefined, 'task-failed')),
  }
}
export type Layouts = ReturnType<typeof useLayouts>

export function LayoutMenu({ layouts: { list, current, saving, open, save, rename, remove }, small }: { layouts: Layouts; small: boolean }) {
  const [naming, setNaming] = useState<{ title: string; value: string; own?: string; done: (name: string) => Promise<boolean> } | null>(null)
  /** A name no layout has yet. */
  const free = (name: string) => { let n = 1, to = name; while (list.some((l) => l.name === to)) to = `${name} ${++n}`; return to }
  const [deleting, setDeleting] = useState<Layout | null>(null)
  const items: MenuEntry[] = [
    ...(current ? [
      { label: 'Save now', lead: <Icon icon={Save} size="sm" />, hint: saving ? 'saving…' : 'saved by itself', onSelect: () => void save(null) },
      { label: 'Save as a copy…', lead: <Icon icon={Copy} size="sm" />, onSelect: () => setNaming({ title: 'Save as a new layout', value: free(`${current.name.slice(0, 70)} (copy)`), done: save }) },
      { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setNaming({ title: 'Rename the layout', value: current.name, own: current.name, done: (n) => rename(current, n) }) },
      { label: 'Delete…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(current) },
    ] as MenuEntry[] : [{ label: 'Save this chart as a layout…', lead: <Icon icon={Save} size="sm" />, onSelect: () => setNaming({ title: 'Save the layout', value: free('My layout'), done: save }) }] as MenuEntry[]),
    ...(list.length ? [{ kind: 'sep' }, { kind: 'label', label: 'Open a layout' }, ...list.map((l) => ({ label: l.name, checked: l.id === current?.id, hint: shortTime(l.updated_at), onSelect: () => void open(l) }))] as MenuEntry[] : []),
  ]
  const name = current?.name ?? 'Layout'
  return (
    <>
      <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly={small} aria-label={current ? `Layout: ${current.name}` : 'Layouts'}><Icon icon={LayoutGrid} size="sm" />{!small && <span className="mkr__layout" dir="auto">{name}</span>}</Button>} items={items} />
      {naming && <NameDialog title={naming.title} value={naming.value} taken={list.map((l) => l.name).filter((n) => n !== naming.own)} onClose={() => setNaming(null)} onDone={naming.done} />}
      {deleting && (
        <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={`Delete “${deleting.name}”?`} text="The layout is deleted from this computer. The chart stays as it is, and so do your scripts, alerts and histories."
          actions={<><Button onClick={() => setDeleting(null)}>Cancel</Button><Button variant="danger" onClick={() => { void remove(deleting); setDeleting(null) }}>Delete</Button></>} />
      )}
    </>
  )
}

function NameDialog({ title, value, taken, onClose, onDone }: { title: string; value: string; taken: string[]; onClose: () => void; onDone: (name: string) => Promise<boolean> }) {
  const [name, setName] = useState(value)
  const is = taken.includes(name.trim()), ok = Boolean(name.trim()) && !is
  const done = async () => { if (ok && (await onDone(name.trim()))) onClose() }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!ok} onClick={() => void done()}>Save</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); void done() }}>
        <label className="d-field"><span className="d-field__label">Name</span><input className="d-input" autoFocus maxLength={80} value={name} onFocus={(e) => e.currentTarget.select()} aria-invalid={is} onChange={(e) => setName(e.target.value)} />{is && <span className="d-field__help">Another layout has this name.</span>}</label>
      </form>
    </Dialog>
  )
}
