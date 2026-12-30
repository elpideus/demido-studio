/* Where things are moved or copied to, chosen in a dialog: a place, and the folders in it, which open where they stand. For who
   does not drag, and has no second window open. */
import { useMemo, useState } from 'react'
import { ChevronsUpDown, Folder, FolderPlus } from 'lucide-react'
import { usePlaces, whereOf, type Dragged } from '@/data/places'
import { Button, Dialog, Icon, Menu, Signal, Skeleton } from '@/ui'
import { plural } from '@/ui/format'
import { NameIt } from './ask'
import { joined, nameOf, seen, told } from './kinds'
import { useFolder } from './listing'
import { bring, make, taken } from './ops'
import { PLACE_SIGN } from './places'
import { Rows, useChosen } from './rows'

const BY_NAME = { by: 'name', down: false } as const

export function WhereTo({ things, from, onClose }: { things: Dragged[]; from: { where: string; path: string }; onClose: () => void }) {
  const places = usePlaces((s) => s.places)?.filter((p) => !p.missing) ?? []
  const [where, setWhere] = useState(from.where)
  const [making, setMaking] = useState(false)
  const place = places.find((p) => whereOf(p) === where)
  const folder = useFolder(where, '', false, BY_NAME)
  const rows = useMemo(() => folder.rows?.filter((r) => r.folder) ?? null, [folder.rows])
  const chosen = useChosen(useMemo(() => rows?.map((r) => r.key) ?? [], [rows]))
  const to = chosen.at ?? '', into = to ? nameOf(to) : (place?.name ?? 'the folder')
  const go = (copy: boolean) => { onClose(); void bring(things, where, to, copy, into) }
  return (
    <>
      <Dialog open onOpenChange={(o) => !o && onClose()} title={things.length === 1 ? `Where ${told(things[0]!.name)} goes` : `Where ${plural(things.length, 'thing')} go`}
        actions={<><Button onClick={onClose}>Cancel</Button><Button onClick={() => go(true)}>Copy here</Button><Button variant="primary" disabled={where === from.where && to === from.path} onClick={() => go(false)}>Move here</Button></>}>
        <div className="files__to-head">
          {places.length > 1 ? <Menu trigger={<Button size="sm"><Icon icon={place ? PLACE_SIGN[place.kind] : Folder} size="sm" /><span className="files__name" dir="auto">{place?.name ?? 'The folder'}</span><Icon icon={ChevronsUpDown} size="sm" /></Button>} items={places.map((p) => ({ label: p.name, lead: <Icon icon={PLACE_SIGN[p.kind]} size="sm" />, checked: p.id === place?.id, onSelect: () => { chosen.only(null); setWhere(whereOf(p)) } }))} /> : <span className="files__name">{place?.name ?? 'The folder'}</span>}
          <Button size="sm" variant="ghost" onClick={() => setMaking(true)}><Icon icon={FolderPlus} size="sm" />New folder</Button>
        </div>
        <div className="files__to" onClick={(e) => { if (e.target === e.currentTarget) chosen.only(null) }}>
          {folder.problem ? <Signal level="caution">{folder.problem}</Signal> : !rows ? <Skeleton rows={6} lead />
            : <Rows rows={rows} label="Folders" chosen={chosen} empty={<p className="app-empty">No folders in it: they go to its top.</p>} onOpen={(r) => folder.fold(r.key, !r.open)} onFold={(r, on) => folder.fold(r.key, on)}
                draw={(r) => <><span className="files__sign" data-folder=""><Icon icon={Folder} /></span><span className="files__name" dir="auto">{seen(r.name)}</span></>} />}
        </div>
        <p className="files__to-said">To <b dir="auto">{to ? [place?.name, ...to.split('/').map(seen)].filter(Boolean).join(' › ') : (place?.name ?? 'the folder')}</b></p>
      </Dialog>
      {making && <NameIt title="A new folder" text={`In ${told(into)}.`} label="Its name" initial="New folder" action="Make it" onClose={() => setMaking(false)}
        done={async (name) => { try { const made = await make(where, joined(to, name), 'folder'); if (to) folder.fold(to, true); chosen.only(made.path); return null } catch (e) { return taken(e, name) } }} />}
    </>
  )
}
