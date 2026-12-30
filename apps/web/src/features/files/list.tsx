/* A folder's files, as a list with columns or as pictures. In a list a folder opens where it stands, so the list is the tree
   too. The same list stands alone in the page, narrow beside an open file, and in a session's folder: what it shows of each
   file follows from its own width. */
import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type DragEvent, type KeyboardEvent, type ReactNode } from 'react'
import { ArrowDown, ArrowUp, CornerUpRight } from 'lucide-react'
import { smallPicture, type FoundLine } from '@/data/files'
import type { Place } from '@/data/places'
import { draftKey, fileUrl, useDrafts, type FolderEntry } from '@/data/session-files'
import { cx, Icon, MenuAt, type MenuEntry, type MenuPlace } from '@/ui'
import { longTime, plural, shortSize, shortTime } from '@/ui/format'
import { inField } from '@/ui/keys'
import { remOf } from '@/ui/room'
import { useScreen } from '@/ui/screen'
import { Naming, useActs, type OtherSide, type VaultActs } from './acts'
import { useBand } from './band'
import { kindOf, nameOf, parentOf, seen, signOf } from './kinds'
import type { By, FileRow, Order } from './listing'
import { carry, letGoIn, takesFiles, thingOf } from './ops'
import { Marked, Rows, scrollerOf, useInView, type Chosen } from './rows'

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
  /** As pictures, and how large they are. */
  pictures?: TileSize | null
  /** What was looked for: then these are what was found. */
  words?: string[]
  /** `said`: a line of it that was found. */
  onOpen: (e: FolderEntry, said?: FoundLine) => void
  /** Goes into a folder. */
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
  /** The folder that is shown beside this one. */
  other?: OtherSide | null
  /** What else can be done with a thing here. */
  more?: (e: FolderEntry) => MenuEntry[]
}

export type TileSize = 's' | 'm' | 'l' | 'xl'
/** How wide a picture's place is at least, and how high the picture, in `rem`. */
const TILES: Record<TileSize, [wide: number, high: number]> = { s: [6.25, 3.5], m: [8.25, 5.75], l: [12.5, 9.5], xl: [19, 15] }
/** Its name in two lines, and the room around. */
const TILE_REST = 4.125, TILE_GAP = 0.25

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
  const { showList, details } = useScreen()
  const own = useActs({ where, place, vault: props.vault, other: props.other, more: props.more, onAbout: details ? () => { if (!details.open) details.toggle() } : undefined, onOpen, onGo: props.vault ? undefined : onGo, onRenamed: props.onRenamed, onDeleted: (gone) => {
    // The next one takes its place, so that the keyboard goes on from there.
    const i = rows.findIndex((r) => r.key === gone), stays = (r: FileRow) => r.entry.path !== gone && !r.key.startsWith(`${gone}/`) && !chosen.keys.has(r.key)
    if (i >= 0) chosen.only((rows.slice(i).find(stays) ?? rows.slice(0, i).reverse().find(stays))?.key ?? null)
    props.onDeleted?.(gone)
  } })
  const acts = props.acts ?? own
  const drafts = useDrafts((s) => s.drafts)
  const cut = useMemo(() => new Set(acts.cut), [acts.cut])
  // A file and lines of it are one thing.
  const picked = useMemo(() => (chosen.keys.size ? [...new Map(rows.filter((r) => chosen.keys.has(r.key)).map((r) => [r.entry.path, r.entry])).values()] : []), [rows, chosen.keys])
  const marker = useRef<HTMLSpanElement>(null)
  useBand(marker, rows, chosen, Boolean(quick))
  const fold = (r: FileRow, on: boolean) => { if (r.open !== undefined) onFold?.(r.key, on) }
  /** Where a list stands beside what is open, a folder opens in it; alone, it is gone into. */
  const openIt = (r: FileRow) => (r.folder ? (r.open !== undefined && (quick || !onGo) ? fold(r, !r.open) : onGo?.(r.entry.path)) : onOpen(r.entry, r.said))
  const press = (r: FileRow, e: React.MouseEvent) => { if (quick && !e.ctrlKey && !e.metaKey && !e.shiftKey && !acts.naming) { openIt(r); if (!r.folder) showList(false) } }
  const menu = (r: FileRow) => acts.menu(chosen.keys.has(r.key) && picked.length > 1 ? picked : [r.entry], { open: Boolean(r.open), toggle: () => fold(r, !r.open) })
  const keys = (e: KeyboardEvent, r: FileRow | undefined) => {
    const mod = e.ctrlKey || e.metaKey, k = e.key.toLowerCase()
    if (mod && !e.altKey && k === 'a') { e.preventDefault(); chosen.set(e.shiftKey ? [] : rows.map((x) => x.key)); return }
    if (mod && !e.altKey && e.shiftKey && k === 'i') { e.preventDefault(); chosen.set(rows.filter((x) => !chosen.keys.has(x.key)).map((x) => x.key)); return }
    // Things are pasted into the folder the keyboard is in: the one a thing opened inside the list lies in.
    const here = r && !words?.length ? parentOf(r.entry.path) : path
    acts.keys(e, picked.length ? picked : r ? [r.entry] : [], here, here === path ? into : nameOf(here))
  }
  const drag = (e: DragEvent, r: FileRow) => carry(e, thingOf(where, r.entry), chosen.keys.has(r.key) ? picked.map((x) => thingOf(where, x)) : [])
  const takes = (e: DragEvent, r: FileRow) => r.folder && takesFiles(e)
  const drop = (e: DragEvent, r: FileRow) => void letGoIn(e, where, r.entry.path, r.name)
  const unsaved = (p: string) => { const d = drafts[draftKey(where, p)]; return Boolean(d && !d.asWritten) }
  const name = (r: FileRow) => (acts.naming === r.key ? <Naming where={where} entry={r.entry} note={Boolean(props.vault) && !r.folder && isNote(r.entry)} onDone={(to) => { acts.renamed(r.entry.path, to); if (to) chosen.only(to.path) }} />
    : <span className="files__name" dir="auto" title={r.name.length > 28 ? seen(r.name) : undefined}><Marked text={seen(r.name)} words={words} /></span>)
  const lined = rows.some((r) => r.said)

  return (
    <>
      <span ref={marker} hidden />
      {pictures && !quick && !lined
        ? <Tiles {...{ rows, chosen, label, where, empty }} size={pictures} name={name} cut={cut} unsaved={unsaved} menu={menu} onOpen={openIt} onKey={keys} onDrag={drag} takes={takes} onDrop={drop} />
        : <Rows rows={rows} label={label} chosen={chosen} several current={current} quick={quick} className="files__rows" flat={!onFold || !rows.some((r) => r.open !== undefined)} empty={empty}
            onPress={press} onOpen={openIt} onFold={onFold ? fold : undefined} onKey={keys} menu={menu} onDrag={drag} takes={takes} onDrop={drop}
            draw={(r) => (r.said ? <SaidLine r={r} /> : <>
              {!(props.vault && !r.folder && isNote(r.entry)) && <span className="files__sign" data-cut={cut.has(r.entry.path) ? '' : undefined} data-folder={r.folder ? '' : undefined}><Icon icon={signOf(r.entry)} /></span>}
              {name(r)}
              {r.entry.link && <span className="files__link" title="A link: what it leads to is elsewhere"><Icon icon={CornerUpRight} size="sm" label="A link" /></span>}
              {r.inside && <span className="files__inside" dir="auto">{seen(r.inside)}</span>}
              {unsaved(r.entry.path) && <span className="files__unsaved">Not saved</span>}
              {props.end ? props.end(r) : <>
                <span className="files__col files__col--kind">{r.folder ? '' : kindOf(r.entry)}</span>
                <span className="files__col files__col--size" title={r.n ? `Found ${plural(r.n, 'time')} in it` : undefined}>{r.folder ? '' : shortSize(r.entry.size)}</span>
                <span className="files__col files__col--changed" title={r.entry.modified ? longTime(r.entry.modified) : undefined}>{r.entry.modified ? shortTime(r.entry.modified) : ''}</span>
              </>}
            </>)} />}
      {!props.acts && own.dialogs}
    </>
  )
}

/** A line of a file that was found, with what was looked for in it. */
function SaidLine({ r }: { r: FileRow }) {
  const { line, before, hit, after } = r.said!
  return <span className="files__line" dir="auto">{line !== null && <span className="files__line-n">{line}</span>}{before}<mark className="rows__mark">{hit}</mark>{after}</span>
}

/* ───────── as pictures ───────── */

/** What the browser draws better, or alone: a drawing at any size, and a kind of picture the core does not open. The file is read
    for it as it is, so only up to a size. */
const DRAWN = /\.(svg|avif)$/i, MOST_DRAWN = 2_000_000

/** The address of a small picture of a file; none for what is no picture. `wide`: how large it is drawn, in points of the window. */
export function lookAt(where: string, e: FolderEntry, wide: number): string | null {
  if (e.kind !== 'file' || !e.size || (e.shown_as !== 'image' && e.shown_as !== 'svg')) return null
  if (DRAWN.test(e.name)) return e.size <= MOST_DRAWN ? `${fileUrl(where, e.path)}${e.modified ? `&at=${e.modified}` : ''}` : null
  return smallPicture(where, e, wide * Math.min(3, window.devicePixelRatio || 1))
}

function Thumb({ where, entry, wide }: { where: string; entry: FolderEntry; wide: number }) {
  const url = lookAt(where, entry, wide)
  const [bad, setBad] = useState<string | null>(null)
  return <span className="files__thumb" data-folder={entry.kind === 'folder' ? '' : undefined}>
    {url && bad !== url ? <img src={url} alt="" loading="lazy" decoding="async" draggable={false} onError={() => setBad(url)} /> : <Icon icon={signOf(entry)} size="xl" />}
  </span>
}

function Tiles({ rows, chosen, label, where, size, name, cut, unsaved, menu, onOpen, onKey, onDrag, takes, onDrop, empty }: {
  rows: FileRow[]; chosen: Chosen; label: string; where: string; size: TileSize; name: (r: FileRow) => ReactNode; cut: ReadonlySet<string>; unsaved: (p: string) => boolean; menu: (r: FileRow) => ReturnType<ReturnType<typeof useActs>['menu']>
  onOpen: (r: FileRow) => void; onKey: (e: KeyboardEvent, r: FileRow | undefined) => void; onDrag: (e: DragEvent, r: FileRow) => void; takes: (e: DragEvent, r: FileRow) => boolean; onDrop: (e: DragEvent, r: FileRow) => void; empty?: ReactNode
}) {
  const id = useId()
  const box = useRef<HTMLDivElement>(null)
  const [over, setOver] = useState<string | null>(null)
  const [asked, setAsked] = useState<(MenuPlace & { key: string }) | null>(null)
  const [wide, high] = TILES[size], line = high + TILE_REST + TILE_GAP
  /** How many stand beside one another. */
  const [cols, setCols] = useState(1)
  const some = rows.length > 0
  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    const look = () => { const rem = remOf(el); setCols(Math.max(1, Math.floor((el.clientWidth + TILE_GAP * rem) / ((wide + TILE_GAP) * rem)))) }
    look()
    const room = new ResizeObserver(look)
    room.observe(el)
    return () => room.disconnect()
  }, [wide, some])
  const lines = Math.ceil(rows.length / cols), { from, to } = useInView(box, lines, line, 2, 2)
  const at = useMemo(() => (chosen.at === null ? -1 : rows.findIndex((r) => r.key === chosen.at)), [rows, chosen.at])
  const reveal = useCallback((i: number) => {
    const el = box.current, around = el && scrollerOf(el)
    if (!el || !around || i < 0) return
    const step = line * remOf(el), top = el.getBoundingClientRect().top - around.getBoundingClientRect().top + Math.floor(i / cols) * step
    if (top < 0) around.scrollTop += top - 4
    else if (top + step > around.clientHeight) around.scrollTop += top + step - around.clientHeight + 4
  }, [cols, line])
  useEffect(() => { reveal(at) }, [at, reveal])
  if (!some) return <>{empty}</>
  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.defaultPrevented || inField(e)) return
    const page = Math.max(1, Math.floor((scrollerOf(e.currentTarget)?.clientHeight ?? 0) / (line * remOf(e.currentTarget)))) * cols
    const step = e.altKey ? 0 : { ArrowRight: 1, ArrowLeft: -1, ArrowDown: cols, ArrowUp: -cols, PageDown: page, PageUp: -page }[e.key]
    if (step || e.key === 'Home' || e.key === 'End') {
      e.preventDefault()
      const last = rows.length - 1, next = e.key === 'Home' ? 0 : e.key === 'End' ? last : at < 0 ? 0 : at + step!
      // Down into a last line that is shorter goes to its end; a page never goes past the ends.
      const row = rows[Math.abs(step ?? 0) === page || (step === cols && next > last && Math.floor(at / cols) < Math.floor(last / cols)) ? Math.max(0, Math.min(last, next)) : next]
      if (row) chosen.go(row.key, e, false)
    } else if (e.key === 'Enter' && !e.altKey && !e.ctrlKey && !e.metaKey && rows[at]) { e.preventDefault(); onOpen(rows[at]!) }
    else if (e.key === ' ' && rows[at]) { e.preventDefault(); chosen.go(rows[at]!.key, { shiftKey: false, ctrlKey: true, metaKey: false }, true) }
    else if ((e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) && rows[at]) { e.preventDefault(); const r = box.current?.querySelector(`[data-tile="${at}"]`)?.getBoundingClientRect(); if (r) setAsked({ x: r.left + 24, y: r.top + 24, keyed: true, key: rows[at]!.key }) }
    else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const next = [...rows.slice(at + 1), ...rows.slice(0, at + 1)].find((r) => r.name.toLocaleLowerCase().startsWith(e.key.toLocaleLowerCase()))
      if (next) { e.preventDefault(); chosen.go(next.key, { shiftKey: false, ctrlKey: false, metaKey: false }, false) }
    } else onKey(e, rows[at])
  }
  const askedRow = asked && rows.find((r) => r.key === asked.key)
  return (
    <div ref={box} className="files__tiles" role="listbox" aria-label={label} aria-multiselectable tabIndex={0} data-item="" data-cols={cols} data-line={line} aria-activedescendant={at >= from * cols && at < to * cols ? `${id}-${at}` : undefined}
      style={{ '--tile-high': `${high}rem`, gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`, gridAutoRows: `${line - TILE_GAP}rem`, paddingBlock: `${from * line}rem ${Math.max(0, lines - to) * line}rem` } as React.CSSProperties}
      onKeyDown={keys} onFocus={(e) => { if (e.target === e.currentTarget && at < 0) chosen.go(rows[0]!.key, { shiftKey: false, ctrlKey: true, metaKey: false }, false) }}>
      {rows.slice(from * cols, to * cols).map((r, n) => {
        const i = from * cols + n, on = chosen.keys.has(r.key)
        return (
          <div key={r.key} id={`${id}-${i}`} data-tile={i} className="files__tile" role="option" aria-label={r.name} aria-selected={on} aria-setsize={rows.length} aria-posinset={i + 1} data-at={i === at ? '' : undefined} data-over={over === r.key ? '' : undefined} data-cut={cut.has(r.entry.path) ? '' : undefined}
            draggable onDragStart={(e) => { if (!on) chosen.only(r.key); onDrag(e, r) }} onDragOver={(e) => { if (takes(e, r)) { e.preventDefault(); e.stopPropagation(); setOver(r.key) } }} onDragLeave={() => setOver(null)}
            onDrop={(e) => { if (!takes(e, r)) return; e.stopPropagation(); setOver(null); onDrop(e, r) }}
            onClick={(e) => { if (!inField(e)) chosen.go(r.key, e, true) }} onDoubleClick={(e) => { if (!inField(e)) onOpen(r) }}
            onContextMenu={(e) => { if (inField(e)) return; e.preventDefault(); if (!on) chosen.only(r.key); setAsked({ x: e.clientX, y: e.clientY, key: r.key }) }}>
            <Thumb where={where} entry={r.entry} wide={Math.max(wide, high) * 16} />
            {name(r)}
            {(r.inside || unsaved(r.entry.path)) && <span className={cx(unsaved(r.entry.path) ? 'files__unsaved' : 'files__inside')} dir="auto">{unsaved(r.entry.path) ? 'Not saved' : seen(r.inside!)}</span>}
          </div>
        )
      })}
      <MenuAt at={asked && askedRow ? asked : null} items={askedRow ? menu(askedRow) : []} onClose={() => { setAsked(null); box.current?.focus({ preventScroll: true }) }} />
    </div>
  )
}
