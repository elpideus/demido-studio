/* The keyboard on the Markets screen, as in TradingView where it has the same; the list of the keys; and the timeframe typed
   on the chart. */
import { useRef, useState, type RefObject } from 'react'
import { Button, Dialog } from '@/ui'
import { inField, useKeysHere } from '@/ui/keys'
import { longOf, minutesOf } from './kept'
import type { Market } from './market'
import { TOOLS } from './shapes'

export function Keys({ m, find, onDate, onAlert }: { m: Market; find: RefObject<HTMLInputElement | null>; onDate: () => void; onAlert: () => void }) {
  const here = useRef<HTMLElement>(null)
  useKeysHere(here, true, (e) => {
    if (inField(e) || (e.target as Element | null)?.closest?.('[role="dialog"], [role="menu"], .app-ask')) return
    const ctrl = e.ctrlKey || e.metaKey, alt = e.altKey && !ctrl, key = e.key.toLowerCase()
    // By where the key is: with Alt some keyboards write another letter.
    const tool = alt ? TOOLS.find((t) => t.key && e.code === `Key${t.key}`) : undefined
    const does = alt ? ({ KeyG: onDate, KeyA: onAlert, KeyL: () => m.setScale(m.scale === 'log' ? 'normal' : 'log'), KeyP: () => m.setScale(m.scale === 'percent' ? 'normal' : 'percent') } as Record<string, (() => void) | undefined>)[e.code] : undefined
    if (tool) m.setTool(tool.value)
    else if (does) does()
    else if (ctrl && !e.altKey && key === 'z') { if (e.shiftKey) m.redo(); else m.undo() }
    else if (ctrl && !e.altKey && key === 'y') m.redo()
    // From wherever one is: on the chart itself it also lets go of what is held.
    else if (e.key === 'Escape' && m.tool !== 'cursor') m.setTool('cursor')
    else if (e.key === '/' && !ctrl && !e.altKey) find.current?.focus()
    else return
    e.preventDefault()
  })
  return <i ref={here} hidden />
}

const LIST: [string, string[]][] = [
  ['Find a symbol', ['/', 'or a letter on the chart']], ['Another timeframe', ['1', '5', 'or a figure on the chart']], ['The next symbol of the watchlist', ['Space']], ['The one before', ['Shift+Space']],
  ['Move through time', ['←', '→']], ['Ten candles at a time', ['Shift+←', 'Shift+→']], ['Nearer and farther', ['+', '−']], ['The first and the newest candle', ['Home', 'End']], ['Go to a date', ['Alt+G']],
  ['A new alert', ['Alt+A']], ['The price axis in equal percents', ['Alt+L']], ['The price axis in percent', ['Alt+P']],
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

/** A figure was typed on the chart: "15" is 15 minutes, "4h" four hours, "d" a day. */
/** `onTaken`: the chart is drawn anew with another timeframe, and what had the keyboard goes with the old one. */
export function TimeframeDialog({ m, typed, onTaken, onClose }: { m: Market; typed: string; onTaken: () => void; onClose: () => void }) {
  const [text, setText] = useState(typed)
  const minutes = minutesOf(text), there = minutes !== null && m.intervals.includes(minutes)
  // "2" can still become "240": what begins so is offered.
  const could = m.intervals.filter((i) => !there && text.trim() && String(i).startsWith(text.trim()))
  const go = () => { const to = there ? minutes : could[0]; if (to === undefined || to === null) return; onTaken(); m.setTimeframe(to); onClose() }
  const said = there ? longOf(minutes) : could.length ? `${longOf(could[0]!)}?` : text.trim() ? `${m.symbol} has candles of ${m.intervals.map(longOf).join(', ')}.` : 'Minutes, or 4h, d, w.'
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Each candle is" actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!there && !could.length} onClick={go}>Show</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); go() }}>
        <label className="d-field"><span className="d-field__label">Timeframe</span><input className="d-input d-input--mono" autoFocus spellCheck={false} value={text} maxLength={12} onFocus={(e) => e.currentTarget.setSelectionRange(text.length, text.length)} onChange={(e) => setText(e.target.value)} /><span className="d-field__help" aria-live="polite">{said}</span></label>
      </form>
    </Dialog>
  )
}
