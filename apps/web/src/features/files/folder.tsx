/* A session's folder as it stands beside its conversation (brief 4.24): its files as a tree, the deleted ones to be put back,
   and each file to look at and, for text, to edit. The pieces are those of Files, narrow: the list (`list.tsx`), the viewer
   (`viewer.tsx`), the names asked for (`ask.tsx`). Only inside the folder: the core checks every path. */
import { useEffect, useMemo, useState } from 'react'
import { FolderOpen, SearchX, Undo2 } from 'lucide-react'
import { listDeleted, putBack, useFolderTick, useFolderTicks, type Deleted, type FolderEntry } from '@/data/session-files'
import { toast } from '@/data/toasts'
import { Button, Empty, Icon, Skeleton, Tip } from '@/ui'
import { longTime } from '@/ui/format'
import { FileList } from './list'
import { signOf, nameOf } from './kinds'
import { useFolder, useSearch } from './listing'
import { useChosen } from './rows'

export { NameIt } from './ask'
export { CHART } from './kinds'
export { Viewer } from './viewer'

const BY_NAME = { by: 'name', down: false } as const

/** The folder as a tree: a press opens a file, and folds and unfolds a folder. `filter`: only what has these letters in its name,
    wherever in the folder it is. */
export function Branch({ session, path, open, onOpen, filter = '', onRenamed, onDeleted }: { session: string; path: string; depth?: number; open: string | null; onOpen: (e: FolderEntry) => void; filter?: string; onRenamed?: (from: string, to: FolderEntry) => void; onDeleted?: (path: string) => void }) {
  const folder = useFolder(session, path, false, BY_NAME)
  const found = useSearch(session, null, path, filter, false)
  const rows = found.rows ?? folder.rows
  const chosen = useChosen(useMemo(() => (rows ?? []).map((r) => r.key), [rows]))
  if (folder.problem) return <p className="app-empty">{folder.problem}</p>
  if (!rows) return <Skeleton rows={6} lead />
  return (
    <div className="files__beside">
      <FileList where={session} path={path} into="the folder" label="The folder's files" rows={rows} chosen={chosen} current={open} quick words={found.words} onOpen={onOpen} onFold={folder.fold} onRenamed={onRenamed} onDeleted={onDeleted}
        empty={found.rows ? (found.busy ? <Skeleton rows={3} lead /> : <Empty icon={SearchX} title="Nothing by that name" />) : <Empty icon={FolderOpen} title="The folder is empty" text="What is made in this session's folder shows here." />} />
      {!found.rows && folder.listing && folder.listing.more > 0 && <p className="app-empty">{folder.listing.more.toLocaleString('en-GB')} more are not listed.</p>}
    </div>
  )
}

/** What was deleted from a folder and is still kept. Read again when the folder changes. */
export function useDeleted(where: string): Deleted[] | null {
  const tick = useFolderTick(where)
  const [kept, setKept] = useState<{ where: string; list: Deleted[] } | null>(null)
  useEffect(() => {
    let alive = true
    listDeleted(where).then((list) => { if (alive) setKept({ where, list }) }, () => { if (alive) setKept({ where, list: [] }) })
    return () => { alive = false }
  }, [where, tick])
  return kept?.where === where ? kept.list : null
}

/** Puts a deleted thing back where it was, and says so when it cannot. */
export async function giveBack(where: string, d: Deleted): Promise<FolderEntry | null> {
  try {
    const back = await putBack(where, d.id)
    useFolderTicks.getState().bump(where)
    return back
  } catch (e) {
    toast(`${nameOf(d.path)} was not put back. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

/** The files and folders deleted from the folder that are still kept, each to be put back. A file put back is opened; a folder
    is shown in the tree. */
export function DeletedFiles({ session, onBack }: { session: string; onBack: (e: FolderEntry) => void }) {
  const kept = useDeleted(session)
  if (!kept?.length) return null
  return (
    <>
      <p className="d-group files__gone-head">Deleted, kept for 30 days</p>
      <ul className="files__gone">
        {kept.map((d) => (
          <li key={d.id}>
            <Icon icon={signOf({ name: nameOf(d.path), kind: d.kind ?? 'file', shown_as: null })} />
            <span className="files__name" dir="auto" title={`${d.path}, deleted ${longTime(d.at)}`}>{nameOf(d.path)}</span>
            <Tip label="Put it back where it was"><Button size="sm" variant="ghost" iconOnly aria-label={`Put ${nameOf(d.path)} back`} onClick={() => void giveBack(session, d).then((back) => { if (back?.kind === 'file') onBack(back) })}><Icon icon={Undo2} size="sm" /></Button></Tip>
          </li>
        ))}
      </ul>
    </>
  )
}
