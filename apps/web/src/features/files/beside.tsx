/* A second folder beside the one that is shown, to carry things from one to the other: its own place and its own way, the same
   list. What is opened in it opens in the window. */
import { useEffect, useMemo } from 'react'
import { ArrowLeftRight, ArrowUp, ChevronsUpDown, FolderOpen, X } from 'lucide-react'
import { whereOf, type Place } from '@/data/places'
import { isUnder, type FolderEntry } from '@/data/session-files'
import { Button, Empty, Icon, Menu, Signal, Skeleton, Tip, type MenuEntry } from '@/ui'
import { inField } from '@/ui/keys'
import type { OtherSide } from './acts'
import { nameOf, onTheWay, parentOf, seen } from './kinds'
import { Columns, FileList, type TileSize } from './list'
import { useFolder, type Order } from './listing'
import { letGoIn, useDropMark, useMoved } from './ops'
import { PLACE_SIGN } from './places'
import { useChosen } from './rows'
import { Way } from './way'

export interface SideAt { where: string; path: string }
const KEPT = 'demido.files.beside'
export function lastBeside(): SideAt | null {
  try { const got = JSON.parse(localStorage.getItem(KEPT) ?? 'null') as SideAt | null; return got && typeof got.where === 'string' && typeof got.path === 'string' ? got : null } catch { return null }
}
export const keepBeside = (at: SideAt | null) => { if (at) localStorage.setItem(KEPT, JSON.stringify(at)); else localStorage.removeItem(KEPT) }

export function Beside({ at, places, order, hidden, pictures, other, onAt, onOrder, onOpen, onSwap, onClose, more }: {
  at: SideAt; places: Place[]; order: Order; hidden: boolean; pictures: TileSize | null; other: OtherSide
  onAt: (at: SideAt) => void; onOrder: (o: Order) => void; onOpen: (where: string, e: FolderEntry) => void; onSwap: () => void; onClose: () => void; more?: (e: FolderEntry) => MenuEntry[]
}) {
  const place = places.find((p) => whereOf(p) === at.where && !p.missing) ?? places.find((p) => !p.missing) ?? null
  const where = place ? whereOf(place) : '', path = where === at.where ? at.path : '', into = path ? nameOf(path) : (place?.name ?? '')
  const folder = useFolder(where, path, hidden, order), rows = folder.rows
  const chosen = useChosen(useMemo(() => (rows ?? []).map((r) => r.key), [rows]))
  const go = (to: string, w = where) => { chosen.only(w === where ? onTheWay(path, to) : null); onAt({ where: w, path: to }) }
  const drop = useDropMark((e) => void letGoIn(e, where, path, into))
  // The folder that is shown went elsewhere, or away: this side goes along, or up to where it was.
  useMoved((from, to, entry) => { if (from.where === where && isUnder(path, from.path)) onAt({ where: to, path: entry.path + path.slice(from.path.length) }) })
  const lost = folder.problem !== null && path !== ''
  useEffect(() => { if (lost) onAt({ where, path: parentOf(path) }) }, [lost]) // eslint-disable-line react-hooks/exhaustive-deps
  if (!place) return null
  return (
    <section className="files__side" aria-label={`Beside it: ${seen(into)}`} onKeyDown={(e) => {
      if (e.defaultPrevented || inField(e) || (e.target as Element).closest('[role="menu"], [role="dialog"]')) return
      const up = (e.key === 'ArrowUp' && e.altKey) || (e.key === 'Backspace' && !e.ctrlKey && !e.metaKey)
      if (up) { e.preventDefault(); e.stopPropagation(); if (path) go(parentOf(path)) }
    }}>
      <header className="files__side-head">
        {path && <Tip label="Up a folder"><Button variant="ghost" size="sm" iconOnly aria-label="Up a folder, on this side" onClick={() => go(parentOf(path))}><Icon icon={ArrowUp} /></Button></Tip>}
        {path ? <Way place={place} where={where} path={parentOf(path)} onGo={go} /> : null}
        {path ? <h2 className="files__name" dir="auto" title={seen(into)}>{seen(into)}</h2>
          : <Menu trigger={<button type="button" className="files__side-place" aria-label={`${place.name}: this place, and the others`}><Icon icon={PLACE_SIGN[place.kind]} size="sm" /><span className="files__name" dir="auto">{place.name}</span><Icon icon={ChevronsUpDown} size="sm" /></button>}
              items={places.filter((p) => !p.missing).map((p) => ({ label: p.name, lead: <Icon icon={PLACE_SIGN[p.kind]} size="sm" />, checked: p.id === place.id, onSelect: () => go('', whereOf(p)) }))} />}
        <span className="files__side-acts">
          <Tip label="Change sides"><Button variant="ghost" size="sm" iconOnly aria-label="Change sides" onClick={onSwap}><Icon icon={ArrowLeftRight} /></Button></Tip>
          <Tip label="Shut this side (F3)"><Button variant="ghost" size="sm" iconOnly aria-label="Shut this side" onClick={onClose}><Icon icon={X} /></Button></Tip>
        </span>
      </header>
      <div className="files__whole" {...drop} onClick={(e) => { if (e.target === e.currentTarget || (e.target as Element).classList.contains('files__scroll')) chosen.only(null) }}>
        {!pictures && rows && rows.length > 0 && <Columns order={order} onOrder={onOrder} />}
        <div className="files__scroll">
          {folder.problem ? <div className="files__said"><Signal level="caution" actions={<Button size="sm" onClick={folder.again}>Try again</Button>}>{seen(into)} could not be opened. {folder.problem}</Signal></div>
            : !rows ? <Skeleton rows={8} lead />
            : <FileList where={where} place={place} path={path} into={into} rows={rows} chosen={chosen} pictures={pictures} label={`What is in ${seen(into)}`} other={other} more={more}
                onOpen={(e) => onOpen(where, e)} onGo={go} onFold={folder.fold} empty={<Empty icon={FolderOpen} title="Nothing here yet" text="Drop things here from the other side." />} />}
        </div>
      </div>
    </section>
  )
}
