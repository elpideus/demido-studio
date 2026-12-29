/* What a screen reader is told that a person who sees the window sees by themselves: an answer that came, a notice.
   One polite place for the whole page (drawn with the notices), so that nothing is said twice or over itself. */
import { create } from 'zustand'

export const useSaid = create<{ text: string }>(() => ({ text: '' }))

/** Says it once, when the screen reader is done with what it is saying. */
export function announce(text: string) {
  // The same words again are said again: the region has to change for that.
  useSaid.setState((s) => ({ text: s.text === text ? `${text}\u00a0` : text }))
}

/** The first sentence of an answer, without its Markdown's marks: enough to know whether to go and read it. */
export function firstSentence(markdown: string): string {
  const plain = markdown
    .replace(/```[\s\S]*?(```|$)/g, ' ')
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/^\s{0,3}(#{1,6}|>|[-*+]|\d+[.)])\s+/gm, '')
    .replace(/[*_`~|]+/g, '')
    .replace(/\s+/g, ' ')
    .trim()
  const end = plain.search(/[.!?…](\s|$)|[。！？]/)
  const first = end < 0 ? plain : plain.slice(0, end + 1)
  return first.length > 200 ? `${first.slice(0, 199)}…` : first
}
