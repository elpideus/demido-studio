/* The panel at the right: a watchlist, with its groups and columns; the open symbol in figures; and the alerts. Each is in a
   fold. */
import { useEffect, useRef, useState } from 'react'
import { ArrowDown, ArrowDownUp, ArrowUp, Bell, ChartCandlestick, ChevronDown, CirclePlus, Columns3, Ellipsis, FolderInput, FolderPlus, ListChecks, ListPlus, Pencil, Plus, Rows3, Star, StarOff, Trash2 } from 'lucide-react'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, ContextMenu, Dialog, Empty, Icon, Menu, Tip, type MenuEntry } from '@/ui'
import { Fold, Group, List, Row } from '@/ui/list'
import { Alerts, type AlertAsk } from './alerts'
import { COMPARE_COLOURS } from './colours'
import { Figures, Moved } from './details'
import { fmt, volume } from './kept'
import { changeOf, COLUMNS, isHeading, sectionsOf, valueOf, type Column, type Order, type Quote } from './lists'
import type { Market } from './market'

/** What is asked for a name: a list, or a heading in one. */
interface Naming { title: string; label: string; value: string; taken: string[]; done: (name: string) => void }
type View = 'lines' | 'table'
const FIRST_COLUMNS: Column[] = ['last', 'change']

export function Watching({ m, onAlert }: { m: Market; onAlert: (a: AlertAsk) => void }) {
  const { symbol, last, list, lists } = m
  const on = m.alerts.filter((a) => a.state === 'on').length
  const [naming, setNaming] = useState<Naming | null>(null)
  const [deleting, setDeleting] = useState(false)
  const view = useSetting<View>('markets.watch_view', 'lines'), columns = useSetting<Column[]>('markets.columns', FIRST_COLUMNS)
  const names = lists.map((l) => l.name), sections = sectionsOf(list.items, m.order, m.quotes)
  const heading = (title: string, value: string, done: (name: string) => void): Naming => ({ title, label: 'Heading', value, taken: list.items.filter((i) => isHeading(i) && i.slice(1) !== value).map((i) => i.slice(1)), done })
  const orders: MenuEntry[] = [{ id: 'own' as Order, label: 'As I put them' }, { id: 'name' as Order, label: 'By name' }, ...COLUMNS.filter((c) => c.id === 'change' || view === 'table' && columns.includes(c.id))].map((o) => ({ label: o.id === 'change' ? 'By how far they moved' : o.label, checked: o.id === m.order, onSelect: () => m.setOrder(o.id) }))
  const open: MenuEntry[] = [
    { kind: 'label', label: 'Watchlists' }, ...lists.map((l) => ({ label: l.name, hint: String(l.items.filter((i) => !isHeading(i)).length), checked: l.id === list.id, onSelect: () => m.openList(l.id) })),
    { kind: 'sep' },
    { label: 'New watchlist…', lead: <Icon icon={ListPlus} size="sm" />, onSelect: () => setNaming({ title: 'New watchlist', label: 'Name', value: '', taken: names, done: m.newList }) },
  ]
  const more: MenuEntry[] = [
    { label: 'Add a heading…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setNaming(heading('Add a heading', '', (name) => m.addHeading(name))) },
    { kind: 'sep' },
    { kind: 'more', label: 'Order', lead: <Icon icon={ArrowDownUp} size="sm" />, items: orders },
    { kind: 'more', label: 'Shown as', lead: <Icon icon={Rows3} size="sm" />, items: [{ label: 'Lines, with names', checked: view === 'lines', onSelect: () => setSetting('markets.watch_view', undefined) }, { label: 'A table', checked: view === 'table', onSelect: () => setSetting('markets.watch_view', 'table') }] },
    ...(view === 'table' ? [{ kind: 'more', label: 'Columns', lead: <Icon icon={Columns3} size="sm" />, items: COLUMNS.map((c) => ({ label: c.label, checked: columns.includes(c.id), stays: true, onSelect: () => setSetting('markets.columns', COLUMNS.map((x) => x.id).filter((x) => (x === c.id ? !columns.includes(x) : columns.includes(x)))) })) } as MenuEntry] : []),
    { kind: 'sep' },
    { label: 'Rename the watchlist…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setNaming({ title: 'Rename the watchlist', label: 'Name', value: list.name, taken: names.filter((n) => n !== list.name), done: m.renameList }) },
    ...(m.removable ? [{ label: 'Delete the watchlist…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(true) } as MenuEntry] : []),
  ]
  const itemsOf = (id: string): MenuEntry[] => {
    const q = m.quotes[id], at = list.items.indexOf(id), none = !q || Number.isNaN(q.last)
    const groups = list.items.map((x, i) => ({ x, i })).filter(({ x }) => isHeading(x))
    return [
      { label: 'Open', lead: <Icon icon={ChartCandlestick} size="sm" />, onSelect: () => m.setSymbol(id) },
      { label: 'Compare with this chart', lead: <Icon icon={CirclePlus} size="sm" />, disabled: id === m.symbol || m.compare.includes(id) || m.compare.length >= COMPARE_COLOURS.length, onSelect: () => m.setCompare([...m.compare, id]) },
      { label: 'Alert on it…', lead: <Icon icon={Bell} size="sm" />, disabled: none, onSelect: () => q && onAlert({ symbol: id, price: q.last }) },
      { kind: 'sep' },
      ...(m.order === 'own' ? [{ label: 'Move up', lead: <Icon icon={ArrowUp} size="sm" />, disabled: at === 0, onSelect: () => m.move(id, -1) }, { label: 'Move down', lead: <Icon icon={ArrowDown} size="sm" />, disabled: at === list.items.length - 1, onSelect: () => m.move(id, 1) }] as MenuEntry[] : []),
      ...(groups.length ? [{ kind: 'more', label: 'Put under', lead: <Icon icon={FolderInput} size="sm" />, items: groups.map(({ x, i }) => ({ label: x.slice(1), onSelect: () => m.moveUnder(id, i) })) } as MenuEntry] : []),
      { label: 'Begin a group here…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setNaming(heading('Begin a group', '', (name) => m.addHeading(name, id))) },
      { kind: 'sep' },
      { label: 'Take off the watchlist', lead: <Icon icon={StarOff} size="sm" />, onSelect: () => m.star(id) },
    ]
  }
  const ofGroup = (at: number, name: string): MenuEntry[] => [
    { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setNaming(heading('Rename the heading', name, (to) => m.renameHeading(at, to))) },
    { label: 'Move up', lead: <Icon icon={ArrowUp} size="sm" />, disabled: at === 0, onSelect: () => m.move(`#${name}`, -1) }, { label: 'Move down', lead: <Icon icon={ArrowDown} size="sm" />, disabled: at === list.items.length - 1, onSelect: () => m.move(`#${name}`, 1) },
    { kind: 'sep' },
    { label: 'Remove the heading', lead: <Icon icon={Trash2} size="sm" />, onSelect: () => m.removeHeading(at) },
  ]
  return (
    <>
      <Fold id="markets.watch" title={list.name} end={<span className="mkr__end">
        <Menu align="end" items={open} trigger={<Button size="sm" variant="ghost" iconOnly aria-label="Watchlists"><Icon icon={ListChecks} size="sm" /></Button>} />
        <Menu align="end" items={more} trigger={<Button size="sm" variant="ghost" iconOnly aria-label="More for the watchlist"><Icon icon={Ellipsis} size="sm" /></Button>} />
      </span>}>
        {!list.items.length ? <Empty compact icon={Star} title="Nothing watched" text="Find a symbol above the chart and press its star." /> : view === 'table' ? <Table m={m} columns={columns} sections={sections} itemsOf={itemsOf} ofGroup={ofGroup} /> : (
          <div className="mkr__watch"><List label={list.name}>
            {sections.map((s) => {
              const rows = s.ids.map((id) => <Watched key={id} id={id} m={m} items={itemsOf(id)} />)
              return s.name === null ? rows : <Group key={`#${s.name}`} label={s.name} fold={`markets.${list.id}.${s.name}`} menu={ofGroup(s.at, s.name)}>{rows}</Group>
            })}
          </List></div>
        )}
      </Fold>
      {last && <Fold id="markets.figures" title={symbol}><Figures m={m} /></Fold>}
      <Fold id="markets.alerts" title="Alerts" end={<span className="mkr__end">{on > 0 && <span className="mkr__n">{on} on</span>}
        <Tip label={`Alert on ${symbol}…`}><Button size="sm" variant="ghost" iconOnly aria-label={`New alert on ${symbol}`} disabled={!last} onClick={() => last && onAlert({ symbol, price: last.c })}><Icon icon={Plus} size="sm" /></Button></Tip></span>}>
        <Alerts m={m} onChange={(a) => onAlert({ symbol: a.symbol, price: a.price, alert: a })} />
      </Fold>
      {naming && <NameIt {...naming} onClose={() => setNaming(null)} />}
      {deleting && (
        <Dialog open onOpenChange={(o) => !o && setDeleting(false)} title={`Delete “${list.name}”?`} text="Only the list goes: the symbols, their alerts and what you drew on them stay."
          actions={<><Button onClick={() => setDeleting(false)}>Cancel</Button><Button variant="danger" onClick={() => { const back = m.removeList(); setDeleting(false); toast(`Deleted the watchlist ${list.name}.`, { label: 'Undo', run: back }) }}>Delete</Button></>} />
      )}
    </>
  )
}

function NameIt({ title, label, value, taken, done, onClose }: Naming & { onClose: () => void }) {
  const [name, setName] = useState(value)
  const is = taken.includes(name.trim()), ok = Boolean(name.trim()) && !is
  const go = () => { if (ok) { done(name.trim()); onClose() } }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title} actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!ok} onClick={go}>Save</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); go() }}>
        <label className="d-field"><span className="d-field__label">{label}</span><input className="d-input" autoFocus maxLength={60} value={name} aria-invalid={is} onFocus={(e) => e.currentTarget.select()} onChange={(e) => setName(e.target.value)} />{is && <span className="d-field__help">There is one of this name.</span>}</label>
      </form>
    </Dialog>
  )
}

/** A price, that lights up for a moment as it changes. */
function Price({ q }: { q: Quote | undefined }) {
  const was = useRef<number | null>(null), last = q?.last ?? NaN
  const [went, setWent] = useState<{ up: boolean; n: number } | null>(null)
  useEffect(() => {
    const before = was.current
    was.current = Number.isNaN(last) ? null : last
    if (before !== null && !Number.isNaN(last) && before !== last) setWent((w) => ({ up: last > before, n: (w?.n ?? 0) + 1 }))
  }, [last])
  return <span key={went?.n} className="mkr__quote" data-went={went ? (went.up ? 'up' : 'down') : undefined} title={q?.why}>{Number.isNaN(last) ? (q ? '–' : '…') : fmt(last)}</span>
}
const hasAlert = (m: Market, id: string) => m.alerts.some((a) => a.symbol === id && a.state === 'on')
const Name = ({ m, id }: { m: Market; id: string }) => <span className="mkr__row">{id}{hasAlert(m, id) && <Icon icon={Bell} size="sm" label="has an alert" />}</span>

function Watched({ id, m, items }: { id: string; m: Market; items: MenuEntry[] }) {
  const q = m.quotes[id]
  return <Row name={id} opens={false} current={id === m.symbol} menu={items} onSelect={() => m.setSymbol(id)} title={<Name m={m} id={id} />} sub={m.symbolOf(id)?.name ?? '–'} end={<Price q={q} />} badge={!q || Number.isNaN(q.last) ? undefined : <Moved by={changeOf(q)} />} />
}

/** The watchlist with the columns the person chose; a press on a heading orders it by that. */
function Table({ m, columns, sections, itemsOf, ofGroup }: { m: Market; columns: Column[]; sections: ReturnType<typeof sectionsOf>; itemsOf: (id: string) => MenuEntry[]; ofGroup: (at: number, name: string) => MenuEntry[] }) {
  const shown = COLUMNS.filter((c) => columns.includes(c.id))
  const cell = (q: Quote | undefined, c: Column) => {
    if (c === 'last') return <Price q={q} />
    const v = valueOf(q, c)
    if (v === null) return '–'
    if (c === 'volume') return volume(v)
    if (c === 'high' || c === 'low') return fmt(v)
    if (c === 'amount') return <span className="mk__change" data-moved={v > 0 ? 'up' : v < 0 ? 'down' : undefined}>{v > 0 ? '+' : v < 0 ? '−' : ''}{fmt(Math.abs(v))}</span>
    return <Moved by={v} />
  }
  const sort = (to: Order, label: string, says: string) => <button type="button" className="mkt__sort" aria-label={`Order by ${says}`} onClick={() => m.setOrder(m.order === to ? 'own' : to)}>{label}{m.order === to && <Icon icon={ChevronDown} size="sm" />}</button>
  return (
    <div className="mkr__watch mkw">
      <table className="app-table mkw__table">
        <thead><tr><th aria-sort={m.order === 'name' ? 'ascending' : undefined}>{sort('name', 'Symbol', 'name')}</th>{shown.map((c) => <th key={c.id} data-num aria-sort={m.order === c.id ? 'descending' : undefined}>{sort(c.id, c.short, c.label.toLowerCase())}</th>)}</tr></thead>
        {sections.map((s) => (
          <tbody key={s.name ?? ''}>
            {s.name !== null && <ContextMenu items={ofGroup(s.at, s.name)}><tr className="mkw__group"><th scope="rowgroup" colSpan={shown.length + 1}>{s.name}</th></tr></ContextMenu>}
            {s.ids.map((id) => (
              <ContextMenu key={id} items={itemsOf(id)}>
                <tr aria-current={id === m.symbol ? 'true' : undefined} onClick={() => m.setSymbol(id)}>
                  <th scope="row"><button type="button" className="mkw__open" title={m.symbolOf(id)?.name}><Name m={m} id={id} /></button></th>
                  {shown.map((c) => <td key={c.id} data-num>{cell(m.quotes[id], c.id)}</td>)}
                </tr>
              </ContextMenu>
            ))}
          </tbody>
        ))}
      </table>
    </div>
  )
}
