/* The drawing tools, down the chart's left edge. In a low window those that do not fit are behind the last button. */
import { useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react'
import { Ellipsis, Eye, EyeOff, Redo2, Trash2, Undo2 } from 'lucide-react'
import { toast } from '@/data/toasts'
import { Button, Icon, Menu, Tip, type MenuEntry } from '@/ui'
import type { Market } from './market'
import { TOOLS } from './shapes'

const hint = (t: (typeof TOOLS)[number]) => (t.key ? `Alt+${t.key}` : t.how === 'Escape' ? 'Esc' : undefined)

export function Tools({ m }: { m: Market }) {
  const box = useRef<HTMLDivElement>(null)
  const [fit, setFit] = useState(TOOLS.length + 4)
  useLayoutEffect(() => {
    const el = box.current
    if (!el) return
    const look = () => {
      const one = el.querySelector('button')?.getBoundingClientRect().height ?? 0
      // The rule between the two groups, and the room at both ends, are about one more.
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
  const room = fit >= TOOLS.length + acts.length ? Infinity : fit - 1
  const tools = TOOLS.slice(0, room), under = acts.slice(0, Math.max(0, room - TOOLS.length))
  // The one in use stays in sight.
  const behind = TOOLS.slice(tools.length), used = behind.find((t) => t.value === m.tool)
  if (used) tools[tools.length - 1] = used
  const rest: MenuEntry[] = [
    ...TOOLS.filter((t) => !tools.includes(t)).map((t) => ({ label: t.label, hint: hint(t), lead: <Icon icon={t.icon} size="sm" />, onSelect: () => m.setTool(t.value) })),
    ...(behind.length ? [{ kind: 'sep' } as MenuEntry] : []),
    ...acts.slice(under.length).map((a) => ({ label: a.label, hint: a.keys, lead: <Icon icon={a.icon} size="sm" />, disabled: a.off, onSelect: a.run })),
  ]
  // One stop for Tab, at the tool in use; the arrows go from one to the next.
  const walk = (e: KeyboardEvent<HTMLDivElement>) => {
    const all = [...e.currentTarget.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')], at = all.indexOf(e.target as HTMLButtonElement)
    const to = ({ ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: all.length - 1 } as Record<string, number>)[e.key]
    if (at < 0 || to === undefined) return
    e.preventDefault()
    all[(to + all.length) % all.length]?.focus()
  }
  return (
    <div ref={box} className="mk__tools" role="toolbar" aria-label="Drawing tools" aria-orientation="vertical" onKeyDown={walk}>
      {tools.map((t) => <Tip key={t.value} side="right" label={<>{t.label}{hint(t) && <> <kbd className="d-kbd">{hint(t)}</kbd></>}</>}><Button variant="ghost" size="sm" iconOnly tabIndex={m.tool === t.value ? 0 : -1} pressed={m.tool === t.value} aria-label={t.label} onClick={() => m.setTool(t.value)}><Icon icon={t.icon} /></Button></Tip>)}
      {under.length > 0 && <hr />}
      {under.map((a) => <Tip key={a.keys ?? a.label} side="right" label={<>{a.label}{a.keys && <> <kbd className="d-kbd">{a.keys}</kbd></>}</>}><Button variant="ghost" size="sm" iconOnly tabIndex={-1} pressed={a.on} disabled={a.off} aria-label={a.label} onClick={a.run}><Icon icon={a.icon} /></Button></Tip>)}
      {room < Infinity && <Menu side="right" align="end" items={rest} trigger={<Button variant="ghost" size="sm" iconOnly tabIndex={-1} aria-label="More drawing tools"><Icon icon={Ellipsis} /></Button>} />}
    </div>
  )
}
