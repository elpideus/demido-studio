/* Formulas in a model's words, found before the words are read as Markdown, which would take them apart: `\(` is a
   bracket to it, `_` and `*` are emphasis, and a `|` ends a table's cell. Each is set apart whole, a mark stands in for it
   while the Markdown is read, and `formula.tsx`, loaded only then, draws it.

   Written as models write them: `$x^2$`, `$$…$$`, `\(…\)` and `\[…\]`. A dollar is money far more often than mathematics, so
   what stands between two of them must also read as a formula. */

export interface Formula {
  /** As it was written, with its signs: what is copied. */
  source: string
  tex: string
  /** On lines of its own. */
  display: boolean
  /** Its end has come. The one being written has none yet, and is shown as its text. */
  whole: boolean
}

/** Two characters no text has (Unicode leaves them to programs), with the formula's place in the list between them. */
const mark = (n: number) => `\uE000${n}\uE001`
const MARK = /\uE000(\d+)\uE001/g

const MOST_IN_A_LINE = 1000
const MOST_APART = 5000

/** A sign that ordinary words do not have. */
const SURE = /[\\^_={}]/
/** Words that stand in formulas without their backslash, as in `$O(n log n)$`. */
const FUNCTIONS = /\b(?:log|ln|exp|sin|cos|tan|min|max|mod|lim|det|gcd|dim|arg)\b/g
const IN_A_WORD = /[\p{Script=Latin}\p{N}]/u
const BLANK_LINE = /\n[ \t>]*\n/

const balanced = (text: string) => {
  let open = 0
  for (const c of text) if ('([{'.includes(c)) open++; else if (')]}'.includes(c) && --open < 0) return false
  return open === 0
}
/** Whether what stands between two dollars is mathematics: `x + y` is, `5 and 10` is not. */
const readsAsFormula = (text: string) => SURE.test(text) || (balanced(text) && !(/\s/.test(text) && /\p{L}{2}/u.test(text.replace(FUNCTIONS, ''))))
/** Whether what stands in `\(…\)` or `\[…\]` is: in Markdown those are also plain brackets, as round a note's number. */
const readsAsBracketed = (text: string) => SURE.test(text) || !(/\p{L}{3}/u.test(text.replace(FUNCTIONS, '')) || /^[\d\s,–-]*$/.test(text))

/** What a line may begin with before its first word: quotes, a point of a list. */
const LEAD = /^[ \t]*(?:(?:>|[-*+]|\d{1,9}[.)])[ \t]*)*$/

/** `text` with a mark in the place of each formula, and the formulas. Code is left alone. Read once from start to end, so that
    a long answer being written costs little each time a word is added. */
export function setApart(text: string, writing = false): { text: string; formulas: Formula[] } {
  const formulas: Formula[] = []
  if (!/\$|\\[([]/.test(text)) return { text, formulas }
  const token = /\\[^\n]|`+|\$+|\n[ \t>]*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+)*(?:`{3,}|~{3,})|\n/g
  let out = ''
  let kept = 0
  let line = 0

  /** Where `end` is next, from `from`; asked again further on, it does not look again at what it has seen. */
  const ends = new Map<string, number>()
  const next = (end: '$$' | '\\)' | '\\]', from: number) => {
    const known = ends.get(end)
    if (known !== undefined && known >= from) return known
    const look = /\\[^\n]|\$+/g
    look.lastIndex = from
    let at = Infinity
    for (let m = look.exec(text); m; m = look.exec(text)) if (m[0] === end) { at = m.index; break }
    ends.set(end, at)
    return at
  }
  const take = (from: number, to: number, inside: string, display: boolean, whole = true) => {
    // In a quote, each of its lines begins with the quote's sign.
    const quoted = text.slice(line, from).match(/^[ \t]*(?:>[ \t]*)+/)
    const tex = (quoted ? inside.replace(/\n[ \t]*(?:>[ \t]?)+/g, '\n') : inside).trim()
    out += text.slice(kept, from) + mark(formulas.length)
    formulas.push({ source: quoted ? text.slice(from, to).replace(/\n[ \t]*(?:>[ \t]?)+/g, '\n') : text.slice(from, to), tex, display, whole })
    kept = token.lastIndex = to
  }
  /** Leaves out a block of code, from its fence to the one that closes it or to the end. */
  const skipFence = (fence: string, from: number) => {
    const close = new RegExp(`\\n[ \\t>]*${fence[0]}{${fence.length},}[ \\t]*(?=\\n|$)`, 'g')
    close.lastIndex = from
    token.lastIndex = close.exec(text) ? close.lastIndex : text.length
  }

  const first = /^[ \t>]*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+)*(`{3,}|~{3,})/.exec(text)
  if (first && !(first[1][0] === '`' && /^[^\n]*`/.test(text.slice(first[0].length)))) skipFence(first[1], first[0].length)

  // A run of backticks that nothing closes in its paragraph is only backticks. Each length is looked for once in each.
  let paragraph = -1
  const unclosed = new Set<number>()

  for (let m = token.exec(text); m; m = token.exec(text)) {
    const at = m.index
    const said = m[0]
    const after = at + said.length
    if (said[0] === '\n') {
      line = at + 1
      const fence = /(`{3,}|~{3,})$/.exec(said)?.[1]
      if (fence && !(fence[0] === '`' && /^[^\n]*`/.test(text.slice(after, after + 200)))) skipFence(fence, after)
      continue
    }
    if (said[0] === '`') {
      if (at > paragraph) {
        const blank = /\n[ \t>]*\n/g
        blank.lastIndex = at
        paragraph = blank.exec(text)?.index ?? text.length
        unclosed.clear()
      }
      if (unclosed.has(said.length)) continue
      const run = /`+/g
      run.lastIndex = after
      let end = -1
      for (let r = run.exec(text); r && r.index < paragraph; r = run.exec(text)) if (r[0].length === said.length) { end = run.lastIndex; break }
      if (end < 0) unclosed.add(said.length)
      else token.lastIndex = end
      continue
    }
    if (said === '\\(' || said === '\\[') {
      const display = said === '\\['
      const end = next(display ? '\\]' : '\\)', after)
      const most = display ? MOST_APART : MOST_IN_A_LINE
      if (end === Infinity) {
        const inside = text.slice(after)
        if (writing && inside.length < most && (display || !BLANK_LINE.test(inside)) && !inside.includes('`')) take(at, text.length, inside, display, false)
        continue
      }
      const inside = text.slice(after, end)
      if (inside.length > most || !inside.trim() || inside.includes('`') || text[end + 2] === '(' || (!display && BLANK_LINE.test(inside)) || !readsAsBracketed(inside)) continue
      take(at, end + 2, inside, display)
      continue
    }
    if (said === '$$') {
      const alone = LEAD.test(text.slice(line, at))
      const end = next('$$', after)
      if (end === Infinity) {
        const inside = text.slice(after)
        if (writing && alone && inside.length < MOST_APART && !inside.includes('`')) take(at, text.length, inside, true, false)
        continue
      }
      const inside = text.slice(after, end)
      const display = alone && /^[ \t]*(?:\n|$)/.test(text.slice(end + 2, end + 200))
      if (inside.length > MOST_APART || !inside.trim() || inside.includes('`') || (!display && (BLANK_LINE.test(inside) || !readsAsFormula(inside)))) continue
      take(at, end + 2, inside, display)
      continue
    }
    if (said === '$') {
      // Amounts, price lists, a shell's variables: a dollar that opens a formula is not the end of a word, and what it opens
      // begins right behind it. Letters of scripts that put no spaces between words may stand on both sides.
      if (IN_A_WORD.test(text[at - 1] ?? '') || !/^(?:[^\s,;:.!?)]|\.\d)/.test(text.slice(after, after + 2))) continue
      const close = /\\[^\n]|\$+/g
      close.lastIndex = after
      let end = close.exec(text)
      while (end && end[0][0] === '\\') end = close.exec(text)
      if (!end || end[0] !== '$' || end.index - after > MOST_IN_A_LINE || /\s/.test(text[end.index - 1])) continue
      const behind = text.slice(end.index + 1, end.index + 5)
      if (IN_A_WORD.test(behind[0] ?? '') && !/^(?:th|st|nd|rd|s|D)\b/.test(behind)) continue
      const inside = text.slice(after, end.index)
      if (inside.includes('`') || BLANK_LINE.test(inside) || !readsAsFormula(inside)) continue
      take(at, end.index + 1, inside, false)
    }
  }
  return { text: out + text.slice(kept), formulas }
}

export interface Node { type: string; value?: string; children?: Node[]; [more: string]: unknown }

/** Puts the formulas in the place of their marks, once the Markdown is read. What is no running text (code, an address, the
    words of a link) gets back what was written. */
export const formulasBack = (formulas: Formula[]) => () => (tree: Node) => {
  const written = (text: string) => text.replace(MARK, (is, n) => formulas[n]?.source ?? is)
  const walk = (node: Node, plain: boolean) => {
    for (const [key, value] of Object.entries(node)) if (key !== 'type' && typeof value === 'string' && value.includes('\uE000')) node[key] = written(value)
    const asWords = plain || node.type === 'link' || node.type === 'linkReference'
    node.children = node.children?.flatMap((child) => {
      if (asWords || child.type !== 'text' || !child.value?.includes('\uE000')) { walk(child, asWords); return [child] }
      return child.value.split(/(\uE000\d+\uE001)/).filter(Boolean).map((part): Node => {
        const formula = formulas[Number(/^\uE000(\d+)\uE001$/.exec(part)?.[1] ?? -1)]
        if (!formula) return { type: 'text', value: part }
        const { source, tex, display, whole } = formula
        return { type: 'formula', data: { hName: 'x-formula', hProperties: { source, tex, display: display ? 'yes' : 'no', whole: whole ? 'yes' : 'no' } } }
      })
    })
    if (!node.children) delete node.children
  }
  if (formulas.length) walk(tree, false)
}

/** The selected words with each formula in them as it was written: a drawn one would be copied as letters in a row.
    Null when there is none, and the browser's own way is right. */
export function selectedSource(sel: Selection | null): { text: string; html: string } | null {
  if (!sel || sel.isCollapsed || sel.rangeCount === 0) return null
  const range = sel.getRangeAt(0)
  const around = range.commonAncestorContainer
  const doc = around.ownerDocument ?? document
  const inside = (around.nodeType === 1 ? around as Element : around.parentElement)?.closest<HTMLElement>('[data-formula]')
  if (inside) return { text: inside.dataset.formula!, html: '' }
  const box = doc.createElement('div')
  box.append(range.cloneContents())
  const drawn = box.querySelectorAll<HTMLElement>('[data-formula]')
  if (!drawn.length) return null
  for (const f of drawn) {
    const written = doc.createElement('span')
    written.style.whiteSpace = 'pre-wrap'
    written.textContent = f.dataset.formula!
    f.replaceWith(written)
  }
  // The browser knows where its lines end only when it is on the page.
  box.className = 'd-prose'
  box.style.cssText = 'position:fixed;inset-inline-start:-200vw'
  doc.body.append(box)
  const text = box.innerText
  box.remove()
  return { text, html: box.innerHTML }
}
