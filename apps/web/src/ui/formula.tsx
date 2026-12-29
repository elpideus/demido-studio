/* Draws formulas: Temml turns LaTeX into MathML, which the browser sets by itself. Loaded only when there is a formula.

   The words are a model's, so nothing in them is trusted. Temml is told not to trust them either (no links, no pictures, no
   HTML), a formula may define no commands of its own (a short one can grow without end), and what Temml gives is not put on
   the page: it is read apart, and only the parts, marks and measures of a formula are drawn. With anything else in it, or
   when it cannot be read, the formula is shown as it was written. */
import { createElement, type ReactNode } from 'react'
import temml from 'temml'
import './formula.css'

const PARTS = new Set('math mrow mi mn mo ms mtext mspace mstyle mpadded mphantom mfrac msqrt mroot msub msup msubsup munder mover munderover mmultiscripts mprescripts none mtable mtr mtd menclose merror span'.split(' '))
const MARKS = new Set('accent columnalign columnspacing depth display displaystyle fence form height largeop linebreak linethickness lspace mathbackground mathcolor mathsize mathvariant maxsize minsize movablelimits notation rowspacing rspace scriptlevel separator stretchy symmetric voffset width'.split(' '))
const STYLES = /^(?:color|background-color|(?:padding|margin|border)(?:-(?:top|right|bottom|left))?|width|height|top|right|bottom|left|text-align|justify-content|font-weight|math-depth|display|position|transform|white-space)$/
const MEASURES = /^(?:[-\w.#% ]|scaleX\(-1\))+$/
/** Deeper than any real one, and well before a browser is slow to lay it out. */
const MOST_DEEP = 40
const MOST_PARTS = 4000
const DEFINES = /\\(?:[egx]?def|(?:future)?let|(?:new|renew|provide)command|(?:re)?newenvironment|DeclareMathOperator|global|long)(?![a-zA-Z])/

class Unreadable extends Error {}

function styled(style: string): Record<string, string> {
  const all: Record<string, string> = {}
  for (const one of style.split(';')) {
    const [name, value] = [one.slice(0, one.indexOf(':')).trim(), one.slice(one.indexOf(':') + 1).trim()]
    if (!one.trim()) continue
    if (!STYLES.test(name) || !MEASURES.test(value) || (name === 'position' && !/^(?:relative|absolute)$/.test(value))) throw new Unreadable(`It would be drawn with "${name}".`)
    all[name.replace(/-(\w)/g, (_, c: string) => c.toUpperCase())] = value
  }
  return all
}

function drawn(tex: string, display: boolean): ReactNode {
  if (DEFINES.test(tex)) throw new Unreadable('It defines commands of its own.')
  // A percent sign begins a remark in LaTeX, and what follows is dropped. Behind a number a model means the sign.
  const said = tex.replace(/(\d)%|([})\]])%(?!\s*\n)/g, '$1$2\\%')
  const html = temml.renderToString(said, { displayMode: display, throwOnError: true, trust: false, maxExpand: 1000, maxSize: [25, 300], wrap: 'tex' })
  // Read into a page of its own, where nothing is loaded and nothing runs.
  const roots = new DOMParser().parseFromString(html, 'text/html').body.children
  if (roots.length !== 1 || roots[0].localName !== 'math') throw new Unreadable('It is not a formula by itself.')
  let parts = 0
  const part = (el: Element, key: number | undefined, deep: number): ReactNode => {
    if (!PARTS.has(el.localName) || deep > MOST_DEEP || ++parts > MOST_PARTS) throw new Unreadable(PARTS.has(el.localName) ? 'It is too large.' : `It holds "${el.localName}".`)
    const props: Record<string, unknown> = { key }
    for (const { name, value } of el.attributes) {
      if (name === 'class') props.className = value
      else if (name === 'style') props.style = styled(value)
      else if (MARKS.has(name)) props[name] = value
      // Names for pointing at it: a page has other things of that name.
      else if (name !== 'id' && name !== 'xmlns') throw new Unreadable(`It is marked with "${name}".`)
    }
    return createElement(el.localName, props, ...[...el.childNodes].map((child, i) => (child.nodeType === 1 ? part(child as Element, i, deep + 1) : child.textContent)))
  }
  return part(roots[0], undefined, 0)
}

export interface Drawn {
  formula?: ReactNode
  /** Why it is not drawn. */
  why?: string
}
/** What was read stays read: the same formula stands in every drawing of an answer. */
const known = new Map<string, Drawn>()

export function draw(tex: string, display: boolean): Drawn {
  const key = `${display ? 'apart' : 'in a line'} ${tex}`
  let is = known.get(key)
  if (!is) {
    try {
      is = { formula: drawn(tex, display) }
    } catch (e) {
      // Temml says where it stopped by underlining letters with combining marks.
      is = { why: (e instanceof Error ? e.message : String(e)).normalize('NFC').replace(/[\u0332\u035f]/g, '').split('\n')[0].trim() }
    }
    if (known.size > 2000) known.clear()
    known.set(key, is)
  }
  return is
}
