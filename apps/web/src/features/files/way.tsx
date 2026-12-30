/* The way to a folder: the folders above it, each to go to and to drop things on; and the path itself, to be typed. */
import { useEffect, useRef, useState } from 'react'
import { ChevronRight, Folder } from 'lucide-react'
import { aboutFile } from '@/data/files'
import { whereOf, type Place } from '@/data/places'
import type { FolderEntry } from '@/data/session-files'
import { toast } from '@/data/toasts'
import { Icon, Menu } from '@/ui'
import { plural } from '@/ui/format'
import { joined, seen } from './kinds'
import { besideIt } from './linked'
import { letGoIn, useDropMark } from './ops'

function Crumb({ label, where, path, onGo }: { label: string; where: string; path: string; onGo: (p: string) => void }) {
  const drop = useDropMark((e) => void letGoIn(e, where, path, label))
  return <><button type="button" className="files__crumb" dir="auto" onClick={() => onGo(path)} {...drop}>{seen(label)}</button><Icon icon={ChevronRight} size="sm" /></>
}
/** The folders above what the head names. With many, the middle ones are behind "…". */
export function Way({ place, where, path, onGo }: { place: Place; where: string; path: string; onGo: (p: string) => void }) {
  const parts = path ? path.split('/') : [], all = parts.map((name, i) => ({ name, path: parts.slice(0, i + 1).join('/') }))
  const hidden = all.length > 2 ? all.slice(0, -1) : [], shown = all.length > 2 ? all.slice(-1) : all
  return (
    <nav className="files__way" aria-label="The folders above">
      <Crumb label={place.name} where={where} path="" onGo={onGo} />
      {hidden.length > 0 && <><Menu trigger={<button type="button" className="files__crumb" aria-label={`${plural(hidden.length, 'folder')} between`}>…</button>} items={hidden.map((h) => ({ label: seen(h.name), lead: <Icon icon={Folder} size="sm" />, onSelect: () => onGo(h.path) }))} /><Icon icon={ChevronRight} size="sm" /></>}
      {shown.map((p) => <Crumb key={p.path} label={p.name} where={where} path={p.path} onGo={onGo} />)}
    </nav>
  )
}

/** Which place a typed path is in, and where in it. A path from the top of the disk is in the place that is nearest to it;
    any other is from the folder that is shown. */
export function typedPath(text: string, places: Place[], now: { where: string; path: string }, home: string | null): { where: string; path: string } | null {
  let t = text.trim().replace(/^(["'])(.*)\1$/, '$2')
  if (home && /^~(?=[\\/]|$)/.test(t)) t = home + t.slice(1)
  const windows = /^[a-z]:[\\/]/i.test(t) || t.startsWith('\\\\'), even = (p: string) => { const s = windows ? p.replace(/\\/g, '/').toLowerCase() : p; return s.replace(/\/+$/, '') }
  if (!windows && !t.startsWith('/')) { const path = besideIt(joined(now.path, 'x'), t); return path !== null ? { where: now.where, path } : /^[./]*$/.test(t) ? { where: now.where, path: '' } : null }
  const whole = even(t), near = places.filter((p) => !p.missing && (whole === even(p.path) || whole.startsWith(`${even(p.path)}/`))).sort((a, b) => b.path.length - a.path.length)[0]
  if (!near) return null
  const rest = (windows ? t.replace(/\\/g, '/') : t).slice(near.path.replace(/[\\/]+$/, '').length).split('/').filter(Boolean)
  return { where: whereOf(near), path: rest.join('/') }
}

export function TypedWay({ places, place, where, path, home, onGo, onOpen, onAdd, onClose }: {
  places: Place[]; place: Place; where: string; path: string; home: string | null; onGo: (where: string, path: string) => void; onOpen: (where: string, e: FolderEntry) => void; onAdd: (path: string) => void; onClose: () => void
}) {
  const [text, setText] = useState(path ? joined(place.path.replace(/\/$/, ''), path) : place.path)
  const box = useRef<HTMLInputElement>(null)
  const busy = useRef(false)
  useEffect(() => { box.current?.focus(); box.current?.select() }, [])
  const go = async () => {
    if (busy.current) return
    const to = typedPath(text, places, { where, path }, home)
    if (!to) { toast('None of the places here holds that.', { label: 'Add it', run: () => onAdd(text.trim()) }); return }
    busy.current = true
    try {
      const { entry } = to.path ? await aboutFile(to.where, to.path) : { entry: null }
      onClose()
      if (entry?.kind === 'file') onOpen(to.where, entry)
      else onGo(to.where, to.path)
    } catch (e) { toast((e as Error).message, undefined, 'task-failed'); box.current?.select() } finally { busy.current = false }
  }
  return <input ref={box} className="d-input d-input--mono files__typed" aria-label="The path to go to" value={text} spellCheck={false} autoComplete="off" onChange={(e) => setText(e.target.value)} onBlur={() => { if (!busy.current) onClose() }}
    onKeyDown={(e) => { if (e.nativeEvent.isComposing) return; if (e.key === 'Enter') { e.preventDefault(); void go() } else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onClose() } }} />
}
