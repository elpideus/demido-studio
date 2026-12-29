/* A file of rows and columns (CSV, TSV) as a table: its first line names the columns, a press on one sorts by it. Read here
   as RFC 4180 says: a value in quotes may hold commas, lines and doubled quotes. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { ArrowDown, ArrowUp, Table2 } from 'lucide-react'
import { Empty, Icon } from '@/ui'

/** What is between the values: a tab, or whichever of the usual ones the first line has most of. */
function between(text: string, name: string): string {
  if (/\.tsv$/i.test(name)) return '\t'
  const line = text.slice(0, text.search(/\r?\n|$/))
  return [',', ';', '\t', '|'].map((c) => [c, line.split(c).length] as const).sort((a, b) => b[1] - a[1])[0]![0]
}
export function readTable(text: string, name = ''): string[][] {
  const sep = between(text, name), rows: string[][] = []
  let row: string[] = [], value = '', quoted = false, i = text.charCodeAt(0) === 0xfeff ? 1 : 0
  for (; i < text.length; i++) {
    const c = text[i]!
    if (quoted) {
      if (c !== '"') value += c
      else if (text[i + 1] === '"') { value += '"'; i++ } else quoted = false
    } else if (c === '"' && value === '') quoted = true
    else if (c === sep) { row.push(value); value = '' }
    else if (c === '\n') { row.push(value.replace(/\r$/, '')); rows.push(row); row = []; value = '' }
    else value += c
  }
  if (value !== '' || row.length) { row.push(value.replace(/\r$/, '')); rows.push(row) }
  return rows.filter((r) => r.length > 1 || r[0] !== '')
}
const number = (s: string) => { const t = s.trim(); return t && /^[-+]?[\d\s'.,]*\d%?$/.test(t) ? Number(t.replace(/[\s'%]/g, '').replace(/,(?=\d{3}\b)/g, '').replace(',', '.')) : NaN }

const AT_ONCE = 200
export function TableView({ text, name }: { text: string; name: string }) {
  const rows = useMemo(() => readTable(text, name), [text, name])
  const head = rows[0] ?? []
  const wide = useMemo(() => rows.slice(0, 500).reduce((n, r) => Math.max(n, r.length), 0), [rows])
  const [order, setOrder] = useState<{ n: number; down: boolean } | null>(null)
  const numbers = useMemo(() => Array.from({ length: wide }, (_, n) => { const some = rows.slice(1, 60).map((r) => r[n] ?? '').filter((v) => v.trim()); return some.length > 0 && some.every((v) => !Number.isNaN(number(v))) }), [rows, wide])
  const body = useMemo(() => {
    const all = rows.slice(1).map((r, i) => ({ r, i }))
    if (!order) return all
    const letters = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' }), way = order.down ? -1 : 1
    return all.sort((a, b) => {
      const x = a.r[order.n] ?? '', y = b.r[order.n] ?? ''
      // What is empty stands last, whichever way.
      if (!x.trim() || !y.trim()) return Number(!x.trim()) - Number(!y.trim())
      return (numbers[order.n] ? number(x) - number(y) : letters.compare(x, y)) * way
    })
  }, [rows, order, numbers])
  const [shown, setShown] = useState(AT_ONCE)
  const end = useRef<HTMLTableRowElement>(null), box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (body.length <= shown || !end.current) return
    const seen = new IntersectionObserver((all) => { if (all.some((e) => e.isIntersecting)) setShown((n) => n + AT_ONCE) }, { root: box.current, rootMargin: '800px' })
    seen.observe(end.current)
    return () => seen.disconnect()
  }, [body.length, shown])
  if (!rows.length) return <div className="files__preview"><Empty icon={Table2} title="An empty table" text="It has no rows yet. Write them in its source." compact /></div>
  return (
    <div ref={box} className="files__table" tabIndex={0} aria-label={`${name}, as a table`}>
      <table>
        <thead><tr><th className="files__table-n" aria-label="Row" />{Array.from({ length: wide }, (_, n) => (
          <th key={n} data-number={numbers[n] ? '' : undefined} aria-sort={order?.n === n ? (order.down ? 'descending' : 'ascending') : undefined}>
            <button type="button" onClick={() => setOrder((o) => (o?.n !== n ? { n, down: false } : o.down ? null : { n, down: true }))}><span>{head[n]?.trim() || `Column ${n + 1}`}</span>{order?.n === n && <Icon icon={order.down ? ArrowDown : ArrowUp} size="sm" />}</button>
          </th>
        ))}</tr></thead>
        <tbody>
          {body.slice(0, shown).map(({ r, i }) => <tr key={i}><td className="files__table-n">{i + 1}</td>{Array.from({ length: wide }, (_, n) => <td key={n} data-number={numbers[n] ? '' : undefined} dir="auto" title={(r[n]?.length ?? 0) > 40 ? r[n] : undefined}>{r[n] ?? ''}</td>)}</tr>)}
          {body.length > shown && <tr ref={end}><td colSpan={wide + 1} /></tr>}
        </tbody>
      </table>
    </div>
  )
}
