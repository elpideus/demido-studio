/* A folder's files, as a list with columns or as pictures. In a list a folder opens where it stands, so the list is the tree
   too. The same list stands alone in the page, narrow beside an open file, and in a session's folder: what it shows of each
   file follows from its own width. */
import { useEffect, useMemo, useRef, useState, type DragEvent, type KeyboardEvent, type ReactNode } from 'react'
import { ArrowDown, ArrowUp } from 'lucide-react'
import type { Place } from '@/data/places'
import { draftKey, fileUrl, useDrafts, type FolderEntry } from '@/data/session-files'
import { cx, Icon, MenuAt, type MenuPlace } from '@/ui'
import { longTime, shortSize, shortTime } from '@/ui/format'
import { inField } from '@/ui/keys'
import { useScreen } from '@/ui/screen'
import { Naming, useActs, type VaultActs } from './acts'
import { kindOf, parentOf, signOf } from './kinds'
import type { By, FileRow, Order } from './listing'
import { carry, letGoIn, takesFiles, thingOf } from './ops'
import { Marked, Rows, type Chosen } from './rows'

export interface FileListProps {
  where: string
  place?: Place | null
  /** The folder that is shown, and what it is called. */
  path: string
  into: string
  rows: FileRow[]
  chosen: Chosen
  current?: string | null
  /** A press opens a thing: for a list beside what is open. Else it chooses, and a double press opens. */
  quick?: boolean
  pictures?: boolean
  words?: string[]
  onOpen: (e: FolderEntry) => void
  onGo?: (path: string) => void
  onFold?: (path: string, open: boolean) => void
  onRenamed?: (from: string, to: FolderEntry) => void
  onDeleted?: (path: string) => void
  label: string
  empty?: ReactNode
  /** The thing whose name is to be changed, asked for from outside (the menu of what is open). */
  acts?: ReturnType<typeof useActs>
  /** The Vault's tree: notes by their names alone, and what stands after a name there. */
  vault?: VaultActs
  end?: (r: FileRow) => ReactNode
}

const isNote = (e: FolderEntry) => e.name.toLowerCase().endsWith('.md')

/** The names of the columns, each sorting by what is in it. */
export function Columns({ order, onOrder }: { order: Order; onOrder: (o: Order) => void }) {
  const one = (by: By, label: string) => (
    <button type="button" className={`files__col files__col--${by}`} aria-label={`Sort by ${label.toLowerCase()}${order.by === by ? (order.down ? ', now the last first' : ', now the first first') : ''}`} aria-pressed={order.by === by}
      onClick={() => onOrder(order.by === by ? { by, down: !order.down } : { by, down: by === 'changed' || by === 'size' })}>
      <span>{label}</span>{order.by === by && <Icon icon={order.down ? ArrowDown : ArrowUp} size="sm" />}
    </button>
  )
  return <div className="files__cols" role="group" aria-label="Columns">{one('name', 'Name')}{one('kind', 'Kind')}{one('size', 'Size')}{one('changed', 'Changed')}</div>
}

export function FileList(props: FileListProps) {
  const { where, place, path, into, rows, chosen, current, quick, pictures, words, onOpen, onGo, onFold, label, empty } = props
  const { showList } = useScreen()
  const own = useActs({ where, place, vault: props.vault, onOpen, onGo, onRenamed: props.onRenamed, onDeleted: (gone) => {
    // The next one takes its place, so that the keyboard goes on from there.
    const i = rows.findIndex((r) => r.key === gone), stays = (r: FileRow) => r.key !== gone && !r.key.startsWith(`${gone}/`) && !chosen.keys.has(r.key)
    if (i >= 0) chosen.only((rows.slice(i).find(stays) ?? rows.slice(0, i).reverse().find(stays))?.key ?? null)
    props.onDeleted?.(gone)
  } })
  const acts = props.acts ?? own
  const drafts = useDrafts((s) => s.drafts)
  const cut = useMemo(() => new Set(acts.cut), [acts.cut])
  const picked = useMemo(() => rows.filter((r) => chosen.keys.has(r.key)).map((r) => r.entry), [rows, chosen.keys])
  const openIt = (r: FileRow) => (r.folder ? (onGo ? onGo(r.entry.path) : onFold?.(r.key, !r.open)) : onOpen(r.entry))
  const press = (r: FileRow, e: React.MouseEvent) => { if (quick && !e.ctrlKey && !e.metaKey && !e.shiftKey && !acts.naming) { if (r.folder) onFold?.(r.key, !r.open); else { onOpen(r.entry); showList(false) } } }
  const menu = (r: FileRow) => acts.menu(chosen.keys.has(r.key) && picked.length > 1 ? picked : [r.entry], { open: Boolean(r.open), toggle: () => onFold?.(r.key, !r.open) })
  const keys = (e: KeyboardEvent, r: FileRow | undefined) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') { e.preventDefault(); chosen.set(rows.map((x) => x.key)); return }
    // Things are pasted into the folder the keyboard is in: the one a thing opened inside the list lies in.
    const here = r && !words?.length ? parentOf(r.entry.path) : path
    acts.keys(e, picked.length ? picked : r ? [r.entry] : [], here, here === path ? into : here)
  }
  const drag = (e: DragEvent, r: FileRow) => carry(e, thingOf(where, r.entry), chosen.keys.has(r.key) ? picked.map((x) => thingOf(where, x)) : [])
  const takes = (e: DragEvent, r: FileRow) => r.folder && takesFiles(e)
  const drop = (e: DragEvent, r: FileRow) => void letGoIn(e, where, r.entry.path, r.name)
  const unsaved = (p: string) => { const d = drafts[draftKey(where, p)]; return Boolean(d && !d.asWritten) }
  const name = (r: FileRow) => (acts.naming === r.key ? <Naming where={where} entry={r.entry} note={Boolean(props.vault) && !r.folder && isNote(r.entry)} onDone={(to) => { acts.renamed(r.entry.path, to); if (to) chosen.only(to.path) }} />
    : <span className="files__name" dir="auto" title={r.name.length > 28 ? r.name : undefined}><Marked text={r.name} words={words} /></span>)

  return (
    <>
      {pictures && !quick
        ? <Tiles {...{ rows, chosen, label, where, empty }} name={name} cut={cut} unsaved={unsaved} menu={menu} onOpen={openIt} onKey={keys} onDrag={drag} takes={takes} onDrop={drop} />
        : <Rows rows={rows} label={label} chosen={chosen} several current={current} quick={quick} className="files__rows" flat={Boolean(words?.length) || !rows.some((r) => r.folder)} empty={empty}
            onPress={press} onOpen={openIt} onFold={onFold && !words?.length ? (r, on) => onFold(r.key, on) : undefined} onKey={keys} menu={menu} onDrag={drag} takes={takes} onDrop={drop}
            draw={(r) => <>
              {!(props.vault && !r.folder && isNote(r.entry)) && <span className="files__sign" data-cut={cut.has(r.entry.path) ? '' : undefined} data-folder={r.folder ? '' : undefined}><Icon icon={signOf(r.entry)} /></span>}
              {name(r)}
              {r.inside && <span className="files__inside" dir="auto">{r.inside}</span>}
              {unsaved(r.entry.path) && <span className="files__unsaved">Not saved</span>}
              {props.end ? props.end(r) : <>
                <span className="files__col files__col--kind">{r.folder ? '' : kindOf(r.entry)}</span>
                <span className="files__col files__col--size">{r.folder ? '' : shortSize(r.entry.size)}</span>
                <span className="files__col files__col--changed" title={r.entry.modified ? longTime(r.entry.modified) : undefined}>{r.entry.modified ? shortTime(r.entry.modified) : ''}</span>
              </>}
            </>} />}
      {!props.acts && own.dialogs}
    </>
  )
}

/* ───────── as pictures ───────── */

/** The largest picture file drawn small: a larger one would be read whole for a few letters' worth of room. */
const MOST_THUMB = 12_000_000

function Thumb({ where, entry }: { where: string; entry: FolderEntry }) {
  const [bad, setBad] = useState(false)
  const drawn = (entry.shown_as === 'image' || entry.shown_as === 'svg') && entry.size > 0 && entry.size < MOST_THUMB && !bad
  return <span className="files__thumb" data-folder={entry.kind === 'folder' ? '' : undefined}>
    {drawn ? <img src={fileUrl(where, entry.path)} alt="" loading="lazy" decoding="async" draggable={false} onError={() => setBad(true)} /> : <Icon icon={signOf(entry)} size="xl" />}
  </span>
}

function Tiles({ rows, chosen, label, where, name, cut, unsaved, menu, onOpen, onKey, onDrag, takes, onDrop, empty }: {
  rows: FileRow[]; chosen: Chosen; label: string; where: string; name: (r: FileRow) => ReactNode; cut: ReadonlySet<string>; unsaved: (p: string) => boolean; menu: (r: FileRow) => ReturnType<ReturnType<typeof useActs>['menu']>
  onOpen: (r: FileRow) => void; onKey: (e: KeyboardEvent, r: FileRow | undefined) => void; onDrag: (e: DragEvent, r: FileRow) => void; takes: (e: DragEvent, r: FileRow) => boolean; onDrop: (e: DragEvent, r: FileRow) => void; empty?: ReactNode
}) {
  const box = useRef<HTMLDivElement>(null)
  const [over, setOver] = useState<string | null>(null)
  const [asked, setAsked] = useState<(MenuPlace & { key: string }) | null>(null)
  const at = rows.findIndex((r) => r.key === chosen.at)
  const tile = (key: string) => box.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`)
  useEffect(() => { if (chosen.at) tile(chosen.at)?.scrollIntoView?.({ block: 'nearest' }) }, [chosen.at])
  if (!rows.length) return <>{empty}</>
  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.defaultPrevented || inField(e)) return
    const first = box.current?.children[0] as HTMLElement | undefined
    const across = first ? [...box.current!.children].filter((c) => (c as HTMLElement).offsetTop === first.offsetTop).length : 1
    const step = e.altKey ? 0 : { ArrowRight: 1, ArrowLeft: -1, ArrowDown: across, ArrowUp: -across }[e.key]
    if (step || e.key === 'Home' || e.key === 'End') {
      e.preventDefault()
      const to = e.key === 'Home' ? 0 : e.key === 'End' ? rows.length - 1 : at < 0 ? 0 : at + step!
      const row = rows[to]
      if (row) chosen.go(row.key, e, false)
    } else if (e.key === 'Enter' && rows[at]) { e.preventDefault(); onOpen(rows[at]!) }
    else if (e.key === ' ' && rows[at]) { e.preventDefault(); chosen.go(rows[at]!.key, { shiftKey: false, ctrlKey: true, metaKey: false }, true) }
    else if ((e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) && rows[at]) { e.preventDefault(); const r = tile(rows[at]!.key)?.getBoundingClientRect(); if (r) setAsked({ x: r.left + 24, y: r.top + 24, keyed: true, key: rows[at]!.key }) }
    else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const next = [...rows.slice(at + 1), ...rows.slice(0, at + 1)].find((r) => r.name.toLocaleLowerCase().startsWith(e.key.toLocaleLowerCase()))
      if (next) { e.preventDefault(); chosen.go(next.key, e, false) }
    } else onKey(e, rows[at])
  }
  const askedRow = asked && rows.find((r) => r.key === asked.key)
  return (
    <div ref={box} className="files__tiles" role="listbox" aria-label={label} aria-multiselectable tabIndex={0} data-item="" aria-activedescendant={at >= 0 ? `tile-${at}` : undefined}
      onKeyDown={keys} onFocus={(e) => { if (e.target === e.currentTarget && at < 0) chosen.go(rows[0]!.key, { shiftKey: false, ctrlKey: true, metaKey: false }, false) }}>
      {/* All of them, so that the keyboard reaches each: the browser lays out only those in view (files.css). */}
      {rows.map((r, i) => {
        const on = chosen.keys.has(r.key)
        return (
          <div key={r.key} id={`tile-${i}`} data-key={r.key} className="files__tile" role="option" aria-label={r.name} aria-selected={on} data-at={i === at ? '' : undefined} data-over={over === r.key ? '' : undefined} data-cut={cut.has(r.entry.path) ? '' : undefined}
            draggable onDragStart={(e) => { if (!on) chosen.only(r.key); onDrag(e, r) }} onDragOver={(e) => { if (takes(e, r)) { e.preventDefault(); e.stopPropagation(); setOver(r.key) } }} onDragLeave={() => setOver(null)}
            onDrop={(e) => { if (!takes(e, r)) return; e.stopPropagation(); setOver(null); onDrop(e, r) }}
            onClick={(e) => { if (!inField(e)) chosen.go(r.key, e, true) }} onDoubleClick={(e) => { if (!inField(e)) onOpen(r) }}
            onContextMenu={(e) => { if (inField(e)) return; e.preventDefault(); if (!on) chosen.only(r.key); setAsked({ x: e.clientX, y: e.clientY, key: r.key }) }}>
            <Thumb where={where} entry={r.entry} />
            {name(r)}
            {(r.inside || unsaved(r.entry.path)) && <span className={cx(unsaved(r.entry.path) ? 'files__unsaved' : 'files__inside')} dir="auto">{unsaved(r.entry.path) ? 'Not saved' : r.inside}</span>}
          </div>
        )
      })}
      <MenuAt at={asked && askedRow ? asked : null} items={askedRow ? menu(askedRow) : []} onClose={() => { setAsked(null); box.current?.focus({ preventScroll: true }) }} />
    </div>
  )
}
