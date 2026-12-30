/* What is in an archive, before it is unpacked: its files and folders as a tree, read by the core without writing anything. */
import { useEffect, useMemo, useState } from 'react'
import { FileArchive, Folder, PackageOpen } from 'lucide-react'
import { readArchive, type Archive } from '@/data/files'
import type { FolderEntry } from '@/data/session-files'
import { Button, Empty, Icon, Signal, Skeleton } from '@/ui'
import { longTime, plural, shortSize, shortTime } from '@/ui/format'
import { nameOf, parentOf, seen, shownAsOf, signOf } from './kinds'
import { unpack } from './ops'
import { Rows, useChosen, type TreeRow } from './rows'

interface Inner extends TreeRow { size: number; modified: number | null }
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' })

/** The rows of a tree made of paths. An archive need not name the folders its files are in: they are there all the same. */
export function treeOf(entries: Archive['entries'], open: ReadonlySet<string>): Inner[] {
  const inside = new Map<string, Inner[]>([['', []]]), known = new Map<string, Inner>()
  const put = (path: string, folder: boolean, size: number, modified: number | null) => {
    const was = known.get(path)
    if (was) { if (folder) was.modified ??= modified; return }
    const up = parentOf(path)
    if (up && !known.has(up)) put(up, true, 0, null)
    const row: Inner = { key: path, name: nameOf(path), depth: path.split('/').length - 1, folder, open: folder ? open.has(path) : undefined, size, modified }
    known.set(path, row)
    if (folder) inside.set(path, [])
    if (!inside.has(up)) inside.set(up, [])
    inside.get(up)!.push(row)
  }
  for (const e of entries) { const path = e.path.replace(/^\/+|\/+$/g, ''); if (path) put(path, e.folder, e.size, e.modified) }
  const out: Inner[] = []
  const add = (path: string) => { for (const r of inside.get(path)!.sort((a, b) => Number(b.folder) - Number(a.folder) || names.compare(a.name, b.name))) { out.push(r); if (r.open) add(r.key) } }
  add('')
  return out
}

export function ArchiveView({ where, entry, onFacts, onOpen }: { where: string; entry: FolderEntry; onFacts: (facts: [string, string][]) => void; /** The folder it was unpacked into. */ onOpen?: (e: FolderEntry) => void }) {
  const [got, setGot] = useState<{ of: string; archive?: Archive; bad?: string } | null>(null)
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set())
  const [round, setRound] = useState(0), [busy, setBusy] = useState(false)
  const of = `${where}\u0000${entry.path}\u0000${entry.modified}`
  useEffect(() => {
    let alive = true
    readArchive(where, entry.path).then((archive) => {
      if (!alive) return
      setGot({ of, archive })
      onFacts([['In it', plural(archive.files, 'file')], ['Unpacked', shortSize(archive.size)]])
      // One folder that holds all of it opens by itself.
      const tops = new Set(archive.entries.map((e) => e.path.split('/')[0]!))
      if (tops.size === 1) setOpen(new Set(tops))
    }, (e: Error) => { if (alive) setGot({ of, bad: e.message }) })
    return () => { alive = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [of, round])
  const archive = got?.of === of ? got.archive : undefined
  const rows = useMemo(() => (archive ? treeOf(archive.entries, open) : null), [archive, open])
  const chosen = useChosen(useMemo(() => rows?.map((r) => r.key) ?? [], [rows]))
  const fold = (key: string, on: boolean) => setOpen((was) => { const next = new Set(was); if (on) next.add(key); else next.delete(key); return next })
  const go = async () => { setBusy(true); const made = await unpack(where, entry); setBusy(false); if (made) onOpen?.(made) }
  const act = <Button variant="primary" disabled={busy} onClick={() => void go()}><Icon icon={PackageOpen} size="sm" />{busy ? 'Unpacking…' : 'Unpack it here'}</Button>
  if (got?.of === of && got.bad) return <div className="files__preview"><Signal level="caution" actions={<Button size="sm" onClick={() => setRound((n) => n + 1)}>Try again</Button>}>What is in {seen(entry.name)} could not be read. {got.bad}</Signal></div>
  if (!archive || !rows) return <div className="files__reading"><Skeleton rows={8} lead /></div>
  if (!rows.length) return <div className="files__preview"><Empty icon={FileArchive} title={archive.locked ? 'What is in it is kept secret' : 'There is nothing in it'} text={archive.locked ? 'Its names too are behind a password. Unpacking asks for it.' : undefined} action={archive.locked ? act : undefined} /></div>
  return (
    <div className="files__archive">
      <div className="files__archive-head"><span>{archive.locked ? 'It opens with a password.' : 'Nothing of it is unpacked yet.'}</span>{act}</div>
      <div className="files__scroll"><div className="files__whole-in">
        <Rows rows={rows} label={`What is in ${seen(entry.name)}`} chosen={chosen} onOpen={(r) => fold(r.key, !r.open)} onFold={(r, on) => fold(r.key, on)} flat={!rows.some((r) => r.folder)}
          draw={(r) => <>
            <span className="files__sign" data-folder={r.folder ? '' : undefined}><Icon icon={r.folder ? Folder : signOf({ name: r.name, kind: 'file', shown_as: shownAsOf(r.name) })} /></span>
            <span className="files__name" dir="auto" title={r.name.length > 28 ? seen(r.name) : undefined}>{seen(r.name)}</span>
            <span className="files__col files__col--size">{r.folder ? '' : shortSize(r.size)}</span>
            <span className="files__col files__col--changed" title={r.modified ? longTime(r.modified) : undefined}>{r.modified ? shortTime(r.modified) : ''}</span>
          </>} />
        {archive.more > 0 && <p className="app-empty">And {plural(archive.more, 'more thing', 'more things')}, not listed here. All of it is unpacked.</p>}
      </div></div>
    </div>
  )
}
