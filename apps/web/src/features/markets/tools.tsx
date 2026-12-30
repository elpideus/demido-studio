/* The drawing tools, down the chart's left edge. Tools of one kind share a button: it has the one used last, and the others
   behind its corner. In a low window the buttons that do not fit are behind the last one. */
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react'
import { Ellipsis, Eye, EyeOff, Redo2, Trash2, Undo2 } from 'lucide-react'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, Icon, Menu, Tip, type MenuEntry } from '@/ui'
import type { Market } from './market'
import { GROUPS, TOOLS, type ToolOf } from './shapes'

const hint = (t: ToolOf) => (t.key ? `Alt+${t.key}` : t.how === 'Escape' ? 'Esc' : undefined)
const toolOf = (value: string) => TOOLS.find((t) => t.value === value)!
const NONE: Record<string, string> = {}

export function Tools({ m }: { m: Market }) {
  const box = useRef<HTMLDivElement>(null)
  const [fit, setFit] = useState(GROUPS.length + 5)
  /** The tool each button has: the one used last. */
  const last = useSetting<Record<string, string>>('markets.tools', NONE)
  useEffect(() => {
    const group = GROUPS.find((g) => g.tools.some((t) => t === m.tool))
    if (group && group.tools.length > 1 && (last[group.label] ?? group.tools[0]) !== m.tool) setSetting('markets.tools', { ...last, [group.label]: m.tool })
  }, [m.tool])
  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    const look = () => {
      const one = el.querySelector('button')?.getBoundingClientRect().height ?? 0
      // The rule between the two parts, and the room at both ends, are about one more.
      if (el.clientHeight && one) setFit(Math.max(2, Math.floor(el.clientHeight / (one + 2)) - 1))
    }
    look()
    const seen = new ResizeObserver(look)
    seen.observe(el)
    return () => seen.disconnect()
  }, [])
  const clear = () => { const id = m.symbol; m.clear(); toast(`Removed ${m.mine.length === 1 ? 'the drawing' : `the ${m.mine.length} drawings`} on ${m.symbol}.`, { label: 'Undo', run: () => m.undo(id) }) }
  const acts = [
    { label: 'Undo', keys: 'Ctrl+Z', icon: Undo2, off: !m.canUndo, run: () => m.undo() },
    { label: 'Redo', keys: 'Ctrl+Shift+Z', icon: Redo2, off: !m.canRedo, run: () => m.redo() },
    { label: m.hideDrawings ? 'Show the drawings' : 'Hide the drawings', icon: m.hideDrawings ? EyeOff : Eye, on: m.hideDrawings, off: !m.mine.length, run: () => m.setHideDrawings(!m.hideDrawings) },
    { label: 'Remove every drawing', icon: Trash2, off: !m.mine.length, run: clear },
  ]
  // Those that do not fit go into the menu, from the end; the button of the menu takes a place too.
  const room = fit >= GROUPS.length + acts.length ? Infinity : fit - 1
  const groups = GROUPS.slice(0, room), under = acts.slice(0, Math.max(0, room - GROUPS.length))
  // The one in use stays in sight.
  const behind = GROUPS.slice(groups.length), used = behind.find((g) => g.tools.some((t) => t === m.tool))
  if (used) groups[groups.length - 1] = used
  const item = (value: string): MenuEntry => { const t = toolOf(value); return { label: t.label, hint: hint(t), lead: <Icon icon={t.icon} size="sm" />, checked: m.tool === t.value ? true : undefined, onSelect: () => m.setTool(t.value) } }
  const rest: MenuEntry[] = [
    ...GROUPS.filter((g) => !groups.includes(g)).flatMap((g) => g.tools.map(item)),
    ...(behind.length ? [{ kind: 'sep' } as MenuEntry] : []),
    ...acts.slice(under.length).map((a) => ({ label: a.label, hint: a.keys, lead: <Icon icon={a.icon} size="sm" />, disabled: a.off, onSelect: a.run })),
  ]
  // One stop for Tab, at the tool in use; the arrows up and down go from one to the next, to the right to those behind it.
  const walk = (e: KeyboardEvent<HTMLDivElement>) => {
    const at = e.target as HTMLElement
    if (e.key === 'ArrowRight') { const corner = at.closest('.mk__tool')?.querySelector<HTMLButtonElement>('.mk__corner'); if (corner && corner !== at) { e.preventDefault(); corner.click() } return }
    const all = [...e.currentTarget.querySelectorAll<HTMLButtonElement>('.d-button:not(:disabled)')], k = all.indexOf(at as HTMLButtonElement)
    const to = ({ ArrowDown: k + 1, ArrowUp: k - 1, Home: 0, End: all.length - 1 } as Record<string, number>)[e.key]
    if (k < 0 || to === undefined) return
    e.preventDefault()
    all[(to + all.length) % all.length]?.focus()
  }
  return (
    <div ref={box} className="mk__tools" role="toolbar" aria-label="Drawing tools" aria-orientation="vertical" onKeyDown={walk}>
      {groups.map((g) => {
        const mine = g.tools.find((v) => v === m.tool), t = toolOf(mine ?? g.tools.find((v) => v === last[g.label]) ?? g.tools[0]!)
        return (
          <span key={g.label} className="mk__tool">
            <Tip side="right" label={<>{t.label}{hint(t) && <> <kbd className="d-kbd">{hint(t)}</kbd></>}</>}><Button variant="ghost" size="sm" iconOnly tabIndex={mine ? 0 : -1} pressed={Boolean(mine)} aria-label={t.label} onClick={() => m.setTool(t.value)}><Icon icon={t.icon} /></Button></Tip>
            {g.tools.length > 1 && <Menu side="right" items={[{ kind: 'label', label: g.label }, ...g.tools.map(item)]} trigger={<button type="button" className="mk__corner" tabIndex={-1} aria-label={`${g.label}: all of them`} />} />}
          </span>
        )
      })}
      {under.length > 0 && <hr />}
      {under.map((a) => <Tip key={a.keys ?? a.label} side="right" label={<>{a.label}{a.keys && <> <kbd className="d-kbd">{a.keys}</kbd></>}</>}><Button variant="ghost" size="sm" iconOnly tabIndex={-1} pressed={a.on} disabled={a.off} aria-label={a.label} onClick={a.run}><Icon icon={a.icon} /></Button></Tip>)}
      {room < Infinity && <Menu side="right" align="end" items={rest} trigger={<Button variant="ghost" size="sm" iconOnly tabIndex={-1} aria-label="More drawing tools"><Icon icon={Ellipsis} /></Button>} />}
    </div>
  )
}
