/* The keys of a browser, as every browser has them. Those Demido's desktop has for itself (Ctrl+J, Ctrl+K, Ctrl+comma,
   Ctrl+Shift+E and O) and AltGr's letters are not among them (`isDesktops`): they stay Demido's while a page has the keyboard. */

type Act = 'new' | 'close' | 'reopen' | 'address' | 'reload' | 'reload-fresh' | 'print' | 'find' | 'found-next' | 'found-before' | 'tab-next' | 'tab-before' | 'tab-last' | `tab-${number}`
  | 'bookmark' | 'history' | 'larger' | 'smaller' | 'as-made' | 'back' | 'forward' | 'stop'

export interface Pressed { key: string; code: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean }

const WITH: Record<string, Act> = {
  t: 'new', w: 'close', l: 'address', r: 'reload', f: 'find', g: 'found-next', d: 'bookmark', h: 'history', p: 'print', '[': 'back', ']': 'forward',
  '=': 'larger', '+': 'larger', '-': 'smaller', '0': 'as-made', '9': 'tab-last', tab: 'tab-next', pagedown: 'tab-next', pageup: 'tab-before',
}
const WITH_SHIFT: Record<string, Act> = { t: 'reopen', r: 'reload-fresh', g: 'found-before', '+': 'larger', tab: 'tab-before' }
const ALONE: Record<string, Act> = { f5: 'reload', escape: 'stop', browserback: 'back', browserforward: 'forward', browserrefresh: 'reload' }

/** What a key press means to a browser; `null` for one that is the page's own. */
export function actOf(e: Pressed): Act | null {
  const key = e.key.toLowerCase(), command = e.ctrlKey || e.metaKey
  if (e.altKey) return command || e.shiftKey ? null : key === 'arrowleft' ? 'back' : key === 'arrowright' ? 'forward' : key === 'd' ? 'address' : null
  if (!command) return key === 'f3' ? (e.shiftKey ? 'found-before' : 'found-next') : e.shiftKey ? null : ALONE[key] ?? null
  if (e.shiftKey) return WITH_SHIFT[key] ?? null
  if (WITH[key]) return WITH[key]
  // By where the key is, too: some keyboards write a figure only with Shift.
  const figure = /^[1-8]$/.test(key) ? key : /^Digit([1-9])$/.exec(e.code)?.[1]
  return figure === '9' ? 'tab-last' : figure ? `tab-${Number(figure)}` : null
}
