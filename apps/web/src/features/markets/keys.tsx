/* The keyboard on the Markets screen, as in TradingView where it has the same; and the list of the keys. */
import { useRef, type RefObject } from 'react'
import { Button, Dialog } from '@/ui'
import { inField, useKeysHere } from '@/ui/keys'
import type { Market } from './market'
import { TOOLS } from './shapes'

export function Keys({ m, find }: { m: Market; find: RefObject<HTMLInputElement | null> }) {
  const here = useRef<HTMLElement>(null)
  useKeysHere(here, true, (e) => {
    if (inField(e) || (e.target as Element | null)?.closest?.('[role="dialog"], [role="menu"], .app-ask')) return
    const ctrl = e.ctrlKey || e.metaKey, key = e.key.toLowerCase()
    // By where the key is: with Alt some keyboards write another letter.
    const tool = e.altKey && !ctrl ? TOOLS.find((t) => t.key && e.code === `Key${t.key}`) : undefined
    if (tool) m.setTool(tool.value)
    else if (ctrl && !e.altKey && key === 'z') { if (e.shiftKey) m.redo(); else m.undo() }
    else if (ctrl && !e.altKey && key === 'y') m.redo()
    else if (e.key === '/' && !ctrl && !e.altKey) find.current?.focus()
    else return
    e.preventDefault()
  })
  return <i ref={here} hidden />
}

const LIST: [string, string[]][] = [
  ['Find a symbol', ['/', 'or a letter on the chart']], ['Move through time', ['←', '→']], ['Ten candles at a time', ['Shift+←', 'Shift+→']], ['Nearer and farther', ['+', '−']], ['The first and the newest candle', ['Home', 'End']],
  ...TOOLS.filter((t) => t.key).map((t): [string, string[]] => [t.label, [`Alt+${t.key}`]]),
  ['Put the tool away', ['Esc']], ['Remove the chosen drawing', ['Delete']], ['Undo and redo a drawing', ['Ctrl+Z', 'Ctrl+Shift+Z']], ['Run the script, in the editor', ['Ctrl+Enter']], ['From one column to the next', ['F6']],
]
export function KeysDialog({ onClose }: { onClose: () => void }) {
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Keys for the chart" text="The wheel zooms, dragging moves the chart, and dragging an axis stretches it. A double press on an axis puts it back." actions={<Button onClick={onClose}>Close</Button>}>
      <dl className="mkr__keys">{LIST.map(([what, keys]) => <div key={what}><dt>{what}</dt><dd>{keys.map((k) => (k.startsWith('or ') ? <span key={k}>{k}</span> : <kbd key={k} className="d-kbd">{k}</kbd>))}</dd></div>)}</dl>
    </Dialog>
  )
}
