/* A note, in an editor that reads it as it will look (DECISIONS I9, research note 46): CodeMirror 6 with Markdown's
   grammar (Lezer) and Obsidian's own marks besides (`[[links]]`, `![[embeds]]`, `#tags`), and a live preview of
   Demido's own: away from the lines being written, the marks are hidden and what they mark is drawn as what it is
   (headings, emphasis, code, links that can be followed, tags, pictures and notes embedded, tasks that can be
   ticked, callouts, rules). Typing `[[` offers the vault's notes. Loaded the first time a note is opened. */
import { useEffect, useRef, type RefObject } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { EditorSelection, EditorState, StateEffect, StateField, type Range, type Text } from '@codemirror/state'
import { Decoration, drawSelection, EditorView, keymap, placeholder, ViewPlugin, WidgetType, type DecorationSet, type ViewUpdate } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands'
import { searchKeymap, highlightSelectionMatches } from '@codemirror/search'
import { syntaxHighlighting, syntaxTree } from '@codemirror/language'
import { languages } from '@codemirror/language-data'
import { markdown, markdownKeymap, markdownLanguage } from '@codemirror/lang-markdown'
import { autocompletion, closeBrackets, type CompletionContext, type CompletionResult } from '@codemirror/autocomplete'
import type { InlineContext, MarkdownConfig } from '@lezer/markdown'
import { tags } from '@lezer/highlight'
import { finding } from '@/features/files/find-panel'
import { DRAGGED } from '@/data/places'
import { codeHighlighter } from '../../ui/code-highlighter'
import { setApart } from '../../ui/formulas'
import { Prose } from '../../ui/prose'
import { Chart } from '../../ui/chart'

/* ───────── Obsidian's marks, for the grammar ───────── */

/** `[[Name#Heading|shown]]` and `![[embed]]`, before Markdown's own links are read. */
const wikiLinks: MarkdownConfig = {
  defineNodes: [{ name: 'WikiLink', style: tags.link }, { name: 'Embed', style: tags.link }, { name: 'WikiMark', style: tags.processingInstruction }],
  parseInline: [{
    name: 'WikiLink',
    before: 'Link',
    parse(cx: InlineContext, next: number, pos: number) {
      const embed = next === 33 && cx.char(pos + 1) === 91 && cx.char(pos + 2) === 91
      if (!embed && !(next === 91 && cx.char(pos + 1) === 91)) return -1
      const open = embed ? pos + 1 : pos
      const rest = cx.slice(open + 2, cx.end)
      const close = rest.indexOf(']]')
      if (close <= 0) return -1
      const inner = rest.slice(0, close)
      if (inner.includes('[[') || inner.includes('\n')) return -1
      const end = open + 2 + close + 2
      return cx.addElement(cx.elt(embed ? 'Embed' : 'WikiLink', pos, end, [cx.elt('WikiMark', pos, open + 2), cx.elt('WikiMark', end - 2, end)]))
    },
  }],
}

/** `#tag`, `#nested/tag`: after a space or the start, not only digits. */
const TAG_CHAR = /[\p{L}\p{N}_\-/]/u
const hashTags: MarkdownConfig = {
  defineNodes: [{ name: 'HashTag', style: tags.labelName }],
  parseInline: [{
    name: 'HashTag',
    before: 'Emphasis',
    parse(cx: InlineContext, next: number, pos: number) {
      if (next !== 35) return -1
      const before = pos > cx.offset ? String.fromCharCode(cx.char(pos - 1)) : ' '
      if (!/[\s(,]/.test(before)) return -1
      let end = pos + 1
      while (end < cx.end && TAG_CHAR.test(String.fromCharCode(cx.char(end)))) end++
      const tag = cx.slice(pos + 1, end).replace(/\/+$/, '')
      if (!tag || /^\d+$/.test(tag)) return -1
      return cx.addElement(cx.elt('HashTag', pos, pos + 1 + tag.length))
    },
  }],
}

/** What a link holds: what it points at, its heading or block, and the text shown for it. */
/** The formula that `text` is, from its first sign to its last, by the rule the answers of a model are read by: a dollar is
    money more often than mathematics. */
export function formulaOf(text: string): { tex: string; apart: boolean } | null {
  const { formulas: [f], text: rest } = setApart(text)
  return f?.whole && f.source === text && rest.length < 5 ? { tex: f.tex, apart: f.display } : null
}
/** `$x^2$`, and `$$…$$` also over several lines. */
const formulas: MarkdownConfig = {
  defineNodes: [{ name: 'Formula', style: tags.special(tags.string) }],
  parseInline: [{
    name: 'Formula',
    before: 'Emphasis',
    parse(cx: InlineContext, next: number, pos: number) {
      if (next !== 36) return -1
      const sign = cx.char(pos + 1) === 36 ? '$$' : '$', rest = cx.slice(pos + sign.length, cx.end)
      const close = sign === '$$' ? rest.indexOf('$$') : /(?<!\\)\$/.exec(rest)?.index ?? -1
      if (close <= 0) return -1
      const end = pos + sign.length * 2 + close
      return formulaOf(cx.slice(pos, end)) ? cx.addElement(cx.elt('Formula', pos, end)) : -1
    },
  }],
}

export function partsOf(inner: string): { target: string; anchor: string; shown: string | null } {
  const [dest, shown] = inner.includes('|') ? [inner.slice(0, inner.indexOf('|')), inner.slice(inner.indexOf('|') + 1)] : [inner, null]
  const hash = dest.indexOf('#')
  return { target: (hash < 0 ? dest : dest.slice(0, hash)).trim(), anchor: hash < 0 ? '' : dest.slice(hash + 1).trim(), shown: shown?.trim() ?? null }
}

/* ───────── what the preview draws ───────── */

export interface NoteHooks {
  /** Where a link leads in the vault, as the core reads it: the file, or none yet. */
  resolve: (target: string) => string | null
  /** The address a file of the vault is fetched from, for a picture. */
  urlOf: (path: string) => string
  /** A note's text, for an embed. */
  textOf: (path: string) => Promise<string>
  /** Follows a link: opens the note (made when it is not there yet), or another file. */
  follow: (target: string, anchor: string, newWindow: boolean) => void
  /** A tag pressed: the notes with it. */
  tag: (tag: string) => void
  /** The notes to offer after `[[`: each with the name a link to it would use. */
  notes: () => { title: string; path: string; link: string; aliases: string[] }[]
  /** The link a file of this vault is written as, when it is let go in the note; `null` for one from elsewhere. */
  linkTo?: (dragged: string) => string[] | null
  /** Puts a file of the computer beside the notes, and gives what shows it in the note. */
  put?: (file: File) => Promise<string | null>
}

/** Where a Markdown link leads, as a name: written for the web, a space in it is `%20`. A name may have a `%` of its own. */
const plain = (address: string) => { try { return decodeURIComponent(address) } catch { return address } }

const PICTURE = /\.(png|jpe?g|gif|webp|svg|bmp|avif)$/i

class LinkWidget extends WidgetType {
  constructor(readonly text: string, readonly target: string, readonly anchor: string, readonly missing: boolean, readonly hooks: NoteHooks) { super() }
  eq(o: LinkWidget) { return o.text === this.text && o.target === this.target && o.anchor === this.anchor && o.missing === this.missing }
  toDOM() {
    const a = document.createElement('a')
    a.className = `cm-wikilink${this.missing ? ' cm-wikilink--missing' : ''}`
    a.textContent = this.text
    a.title = this.missing ? `${this.target}: not there yet. Press to make it.` : this.anchor ? `${this.target} › ${this.anchor}` : this.target
    a.href = '#'
    // Followed as it is pressed: the cursor does not move into its line first (which would draw the line as its
    // source, and this link no longer).
    a.onmousedown = (e) => { if (e.button !== 0) return; e.preventDefault(); e.stopPropagation(); this.hooks.follow(this.target, this.anchor, e.ctrlKey || e.metaKey) }
    a.onclick = (e) => e.preventDefault()
    a.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); this.hooks.follow(this.target, this.anchor, e.ctrlKey || e.metaKey) } }
    return a
  }
  ignoreEvent() { return true }
}

class PictureWidget extends WidgetType {
  constructor(readonly src: string, readonly alt: string, readonly width: string | null) { super() }
  eq(o: PictureWidget) { return o.src === this.src && o.width === this.width }
  toDOM() {
    const img = document.createElement('img')
    img.className = 'cm-embed-picture'
    img.src = this.src
    img.alt = this.alt
    if (this.width && /^\d+$/.test(this.width)) img.style.width = `${this.width}px`
    return img
  }
}

class NoteEmbedWidget extends WidgetType {
  root: Root | null = null
  constructor(readonly path: string, readonly anchor: string, readonly hooks: NoteHooks) { super() }
  eq(o: NoteEmbedWidget) { return o.path === this.path && o.anchor === this.anchor }
  toDOM() {
    const box = document.createElement('div')
    box.className = 'cm-embed-note'
    const head = document.createElement('a')
    head.className = 'cm-embed-note__head'
    head.textContent = this.path.replace(/\.md$/i, '') + (this.anchor ? ` › ${this.anchor}` : '')
    head.href = '#'
    head.onmousedown = (e) => { if (e.button !== 0) return; e.preventDefault(); e.stopPropagation(); this.hooks.follow(this.path, this.anchor, e.ctrlKey || e.metaKey) }
    head.onclick = (e) => e.preventDefault()
    const body = document.createElement('div')
    box.append(head, body)
    this.root = createRoot(body)
    void this.hooks.textOf(this.path).then((text) => this.root?.render(<Prose text={asWords(section(text, this.anchor))} />), () => this.root?.render(<p>Not read.</p>))
    return box
  }
  ignoreEvent() { return true }
  destroy() { const r = this.root; this.root = null; queueMicrotask(() => r?.unmount()) }
}

/** Whether the note is being written in: the editor has the keys. */
const focused = StateEffect.define<boolean>()

/** A chart in the note (a block fenced as `mermaid`), drawn. A double press on it goes into its text. */
class ChartWidget extends WidgetType {
  root: Root | null = null
  constructor(readonly source: string) { super() }
  eq(o: ChartWidget) { return o.source === this.source }
  toDOM(view: EditorView) {
    const box = document.createElement('div')
    box.className = 'cm-chart'
    this.root = createRoot(box)
    const write = () => {
      // The end of its first line: the next are its text.
      const at = view.state.doc.lineAt(view.posAtDOM(box)).to
      view.focus()
      view.dispatch({ selection: { anchor: at }, effects: focused.of(true) })
    }
    this.root.render(<Chart source={this.source} onWrite={view.state.readOnly ? undefined : write} />)
    // It is measured again once it is drawn: until then it is as high as its text.
    const seen = new ResizeObserver(() => view.requestMeasure())
    seen.observe(box)
    return box
  }
  ignoreEvent() { return true }
  destroy() { const r = this.root; this.root = null; queueMicrotask(() => r?.unmount()) }
}

/** A formula, drawn by what draws those of an answer. A press on it shows how it is written. */
class FormulaWidget extends WidgetType {
  root: Root | null = null
  constructor(readonly source: string, readonly tex: string, readonly apart: boolean) { super() }
  eq(o: FormulaWidget) { return o.source === this.source && o.apart === this.apart }
  toDOM(view?: EditorView) {
    const box = document.createElement(this.apart ? 'div' : 'span')
    box.className = this.apart ? 'cm-formula cm-formula--apart' : 'cm-formula'
    box.textContent = this.source
    void import('../../ui/formula').then((m) => {
      const { formula, why } = m.draw(this.tex, this.apart)
      if (!formula) { box.title = `Not drawn. ${why}`; return }
      box.textContent = ''
      this.root = createRoot(box)
      this.root.render(formula)
      requestAnimationFrame(() => view?.requestMeasure())
    }, () => {})
    return box
  }
  ignoreEvent() { return false }
  destroy() { const r = this.root; this.root = null; queueMicrotask(() => r?.unmount()) }
}

/** The cells of a table's line; `\|` is a letter of a cell, also inside `[[Name\|shown]]`. */
export const cellsOf = (line: string): string[] => line.trim().replace(/^\|/, '').replace(/(?<!\\)\|\s*$/, '').split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, '|'))

/** A cell's text with its marks drawn: links, emphasis, code, tags. */
function drawInline(into: HTMLElement, text: string, hooks: NoteHooks) {
  const mark = /(!?\[\[[^\]]+\]\])|\[([^\]]+)\]\((\S+?)\)|\*\*(.+?)\*\*|~~(.+?)~~|\*([^*\s][^*]*)\*|`([^`]+)`|(?<![\p{L}\p{N}&/])#([\p{L}\p{N}_\-/]*\p{L}[\p{L}\p{N}_\-/]*)|(\$[^$\n]+\$)|<br\s*\/?>/giu
  let done = 0
  const piece = (tag: string, cls: string, words: string) => { const el = document.createElement(tag); el.className = cls; drawInline(el, words, hooks); into.append(el) }
  for (const m of text.matchAll(mark)) {
    into.append(text.slice(done, m.index))
    done = m.index + m[0].length
    if (m[1]) {
      const { target, anchor, shown } = partsOf(m[1].replace(/^!?\[\[|\]\]$/g, ''))
      into.append(new LinkWidget(shown || (anchor ? `${target}${target ? ' › ' : ''}${anchor}` : target), target, anchor, Boolean(target) && hooks.resolve(target) === null, hooks).toDOM())
    } else if (m[2]) {
      const a = document.createElement('a')
      a.className = 'cm-mdlink'; a.textContent = m[2]; a.title = m[3]!
      a.onmousedown = (e) => { e.preventDefault(); e.stopPropagation(); if (!goOut(m[3]!)) { const { target, anchor } = partsOf(plain(m[3]!)); hooks.follow(target, anchor, e.ctrlKey || e.metaKey) } }
      into.append(a)
    } else if (m[4]) piece('span', 'cm-strong', m[4])
    else if (m[5]) piece('span', 'cm-strike', m[5])
    else if (m[6]) piece('span', 'cm-em', m[6])
    else if (m[7]) { const c = document.createElement('code'); c.className = 'cm-inline-code'; c.textContent = m[7]; into.append(c) }
    else if (m[8]) { const t = document.createElement('span'); t.className = 'cm-hashtag'; t.dataset.tag = m[8]; t.textContent = `#${m[8]}`; into.append(t) }
    else if (m[9]) { const f = formulaOf(m[9]); into.append(f ? new FormulaWidget(m[9], f.tex, false).toDOM() : m[9]) }
    else into.append(document.createElement('br'))
  }
  into.append(text.slice(done))
}

/** Opens an address of the web. False when it is none: it is a file of the vault then. */
function goOut(address: string): boolean {
  if (!/^[a-z][a-z0-9+.-]*:/i.test(address)) return false
  if (/^(https?|mailto|tel):/i.test(address)) window.open(address, '_blank', 'noopener,noreferrer')
  return true
}

/** A table in the note, drawn. Pressed, the cursor goes into the row that was pressed, and it is text again. */
class TableWidget extends WidgetType {
  constructor(readonly source: string, readonly hooks: NoteHooks) { super() }
  eq(o: TableWidget) { return o.source === this.source }
  toDOM(view: EditorView) {
    const box = document.createElement('div'), table = document.createElement('table')
    box.className = 'cm-table'
    const lines = this.source.split('\n'), ways = cellsOf(lines[1] ?? '').map((c) => (/^:.*:$/.test(c) ? 'center' : /:$/.test(c) ? 'end' : ''))
    lines.forEach((line, i) => {
      if (i === 1 || !line.trim()) return
      const tr = document.createElement('tr')
      tr.dataset.line = String(i)
      const cells = cellsOf(line)
      for (let n = 0; n < ways.length; n++) {
        const cell = document.createElement(i ? 'td' : 'th')
        cell.dir = 'auto'
        if (ways[n]) cell.style.textAlign = ways[n]!
        drawInline(cell, cells[n] ?? '', this.hooks)
        tr.append(cell)
      }
      table.append(tr)
    })
    box.append(table)
    box.onmousedown = (e) => {
      if (e.button !== 0 || view.state.readOnly) return
      e.preventDefault()
      const row = Number((e.target as HTMLElement).closest('tr')?.dataset.line ?? 0)
      const at = view.state.doc.line(Math.min(view.state.doc.lineAt(view.posAtDOM(box)).number + row, view.state.doc.lines)).to
      view.focus()
      view.dispatch({ selection: { anchor: at }, effects: focused.of(true) })
    }
    return box
  }
  ignoreEvent() { return true }
}

/** The note's charts and tables, each drawn in place of its text while the cursor is elsewhere. Kept apart from the rest of the
    preview: what stands for whole lines is the editor's state, not its view's. */
const drawnWhole = (hooks: NoteHooks) => StateField.define<{ drawn: DecorationSet; focus: boolean }>({
  create: (state) => ({ drawn: wholeIn(state, false, hooks), focus: false }),
  update(was, tr) {
    const told = tr.effects.find((e) => e.is(focused))
    const focus = told ? (told.value as boolean) : was.focus
    if (!tr.docChanged && !tr.selection && focus === was.focus && syntaxTree(tr.startState) === syntaxTree(tr.state)) return was
    return { drawn: wholeIn(tr.state, focus, hooks), focus }
  },
  provide: (f) => EditorView.decorations.from(f, (v) => v.drawn),
})

/** Whether nothing else stands on the lines of a formula that is set apart. */
const aloneOn = (doc: Text, at: { from: number; to: number }) => doc.sliceString(at.from, at.from + 2) === '$$' && doc.lineAt(at.from).text.trimStart().startsWith('$$') && doc.sliceString(doc.lineAt(at.from).from, doc.lineAt(at.to).to).trim() === doc.sliceString(at.from, at.to)

function wholeIn(state: EditorState, focus: boolean, hooks: NoteHooks): DecorationSet {
  const out: Range<Decoration>[] = []
  const { doc, selection } = state
  syntaxTree(state).iterate({
    enter: (node) => {
      if (node.name === 'Formula') {
        // One between two "$$" that has its lines for itself.
        const first = doc.lineAt(node.from), last = doc.lineAt(node.to), source = doc.sliceString(node.from, node.to), f = aloneOn(doc, node) ? formulaOf(source) : null
        if (f && !(focus && selection.ranges.some((r) => r.from <= last.to && r.to >= first.from))) out.push(Decoration.replace({ widget: new FormulaWidget(source, f.tex, true), block: true }).range(first.from, last.to))
        return false
      }
      if (node.name !== 'FencedCode' && node.name !== 'Table') return
      // Inside a quote or a list its lines begin with their marks: left as text.
      const first = doc.lineAt(node.from), last = doc.lineAt(node.to)
      if (node.name === 'Table' ? node.from !== first.from : !/^\s*(`{3,}|~{3,})\s*mermaid\s*$/i.test(first.text) || last.number - first.number < 2) return false
      if (focus && selection.ranges.some((r) => r.from <= last.to && r.to >= first.from)) return false
      const source = node.name === 'Table' ? doc.sliceString(first.from, last.to) : doc.sliceString(first.to + 1, last.from - 1)
      if (source.trim()) out.push(Decoration.replace({ widget: node.name === 'Table' ? new TableWidget(source, hooks) : new ChartWidget(source), block: true }).range(first.from, last.to))
      return false
    },
  })
  return Decoration.set(out, true)
}

/** Obsidian's links in an embedded note, as the words they show: the renderer does not read them. */
function asWords(text: string): string {
  return text.replace(/!?\[\[([^\]|]+)\|([^\]]+)\]\]/g, '$2').replace(/!?\[\[([^\]]+)\]\]/g, (_, t: string) => t.split('#')[0])
}

/** The part of a note an embed shows: a heading's section, or a block's paragraph; the whole note without its
    properties otherwise. */
function section(text: string, anchor: string): string {
  const body = text.replace(/\r\n/g, '\n').replace(/^---\n[\s\S]*?\n---\n?/, '')
  if (!anchor) return body.slice(0, 4000)
  if (anchor.startsWith('^')) {
    const id = anchor.slice(1)
    const block = body.split(/\n\s*\n/).find((p) => new RegExp(`\\s\\^${id}\\s*$`).test(p))
    return (block ?? '').replace(new RegExp(`\\s\\^${id}\\s*$`), '')
  }
  const lines = body.split('\n')
  const name = anchor.split('#').at(-1)!.trim().toLowerCase()
  const at = lines.findIndex((l) => /^#{1,6}\s/.test(l) && l.replace(/^#+\s*/, '').trim().toLowerCase() === name)
  if (at < 0) return ''
  const level = lines[at].match(/^#+/)![0].length
  const end = lines.findIndex((l, i) => i > at && new RegExp(`^#{1,${level}}\\s`).test(l))
  return lines.slice(at, end < 0 ? undefined : end).join('\n')
}

class CheckWidget extends WidgetType {
  constructor(readonly checked: boolean, readonly at: number) { super() }
  eq(o: CheckWidget) { return o.checked === this.checked && o.at === this.at }
  toDOM(view: EditorView) {
    const box = document.createElement('input')
    box.type = 'checkbox'
    box.className = 'cm-task'
    box.checked = this.checked
    box.onmousedown = (e) => e.preventDefault()
    box.onclick = () => view.dispatch({ changes: { from: this.at + 1, to: this.at + 2, insert: this.checked ? ' ' : 'x' } })
    return box
  }
  ignoreEvent() { return false }
}

class BulletWidget extends WidgetType {
  eq() { return true }
  toDOM() { const s = document.createElement('span'); s.className = 'cm-bullet'; s.textContent = '•'; return s }
}

class RuleWidget extends WidgetType {
  eq() { return true }
  toDOM() { const s = document.createElement('span'); s.className = 'cm-rule'; return s }
}

const hidden = Decoration.replace({})
const CALLOUT = /^\s*>\s*\[!([\w-]+)\]([+-]?)\s*(.*)$/

function decorate(view: EditorView, hooks: NoteHooks): DecorationSet {
  const { state } = view
  const doc = state.doc
  // The lines being written show their marks.
  const writing = new Set<number>()
  for (const r of state.selection.ranges) {
    for (let n = doc.lineAt(r.from).number; n <= doc.lineAt(r.to).number; n++) writing.add(n)
  }
  const out: Range<Decoration>[] = []
  const lineOf = (pos: number) => doc.lineAt(pos).number
  const shown = (from: number) => !view.hasFocus || !writing.has(lineOf(from))
  const lineClass = (pos: number, cls: string) => out.push(Decoration.line({ class: cls }).range(doc.lineAt(pos).from))
  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter: (node) => {
        const name = node.name
        const heading = /^ATXHeading(\d)$/.exec(name)
        if (heading) { lineClass(node.from, `cm-h cm-h${heading[1]}`); return }
        switch (name) {
          case 'HeaderMark': {
            if (node.node.parent?.name.startsWith('ATXHeading') && shown(node.from)) {
              const next = doc.sliceString(node.to, node.to + 1) === ' ' ? node.to + 1 : node.to
              out.push(hidden.range(node.from, next))
            }
            return
          }
          case 'Emphasis': out.push(Decoration.mark({ class: 'cm-em' }).range(node.from, node.to)); return
          case 'StrongEmphasis': out.push(Decoration.mark({ class: 'cm-strong' }).range(node.from, node.to)); return
          case 'Strikethrough': out.push(Decoration.mark({ class: 'cm-strike' }).range(node.from, node.to)); return
          case 'Formula': {
            const source = doc.sliceString(node.from, node.to), f = shown(node.from) && !source.includes('\n') && !aloneOn(doc, node) ? formulaOf(source) : null
            if (f) out.push(Decoration.replace({ widget: new FormulaWidget(source, f.tex, false) }).range(node.from, node.to))
            return false
          }
          case 'InlineCode': out.push(Decoration.mark({ class: 'cm-inline-code' }).range(node.from, node.to)); return
          case 'EmphasisMark':
          case 'StrikethroughMark':
            if (shown(node.from)) out.push(hidden.range(node.from, node.to))
            return
          case 'CodeMark':
            if (node.node.parent?.name === 'InlineCode' && shown(node.from)) out.push(hidden.range(node.from, node.to))
            return
          case 'Image': {
            // Markdown's own picture, `![words](pics/x.png)`, its width after the words as Obsidian has it: `![words|200](…)`.
            const m = /^!\[([^\]]*)\]\(\s*(?:<([^>]*)>|(\S+?))(?:\s+["'(].*)?\s*\)$/.exec(doc.sliceString(node.from, node.to))
            if (!m || !shown(node.from)) { out.push(Decoration.mark({ class: 'cm-wikilink-source' }).range(node.from, node.to)); return false }
            const address = m[2] ?? m[3], [, words, width] = /^(.*?)(?:\|(\d+)(?:x\d+)?)?$/.exec(m[1])!
            const inside = /^data:image\//i.test(address)
            if (!inside && /^[a-z][a-z0-9+.-]*:/i.test(address)) {
              // A picture kept elsewhere is not fetched: who keeps it would know that the note is read. Its words lead to it.
              out.push(Decoration.mark({ class: 'cm-mdlink cm-mdlink--out', attributes: { title: address } }).range(node.from, node.to))
              if (words) { out.push(hidden.range(node.from, node.from + 2)); out.push(hidden.range(node.from + 2 + words.length, node.to)) }
              return false
            }
            const target = partsOf(plain(address)).target
            const to = inside ? null : hooks.resolve(target)
            out.push(Decoration.replace({ widget: inside || (to && PICTURE.test(to)) ? new PictureWidget(inside ? address : hooks.urlOf(to!), words || target, width ?? null) : new LinkWidget(words || target, target, '', to === null, hooks) }).range(node.from, node.to))
            return false
          }
          case 'Link': {
            // Markdown's own link: its text drawn as a link, the brackets and the address hidden.
            const text = doc.sliceString(node.from, node.to)
            const m = /^\[([^\]]*)\]\(([^)]*)\)$/.exec(text)
            if (!m || !shown(node.from)) { out.push(Decoration.mark({ class: 'cm-mdlink' }).range(node.from, node.to)); return false }
            const address = m[2].trim()
            if (/^[a-z][a-z0-9+.-]*:/i.test(address)) {
              out.push(Decoration.mark({ class: 'cm-mdlink cm-mdlink--out', attributes: { title: address } }).range(node.from, node.to))
              out.push(hidden.range(node.from, node.from + 1))
              out.push(hidden.range(node.from + 1 + m[1].length, node.to))
              return false
            }
            const { target, anchor } = partsOf(plain(address))
            out.push(Decoration.replace({ widget: new LinkWidget(m[1] || target, target, anchor, hooks.resolve(target) === null, hooks) }).range(node.from, node.to))
            return false
          }
          case 'WikiLink':
          case 'Embed': {
            const embed = name === 'Embed'
            const raw = doc.sliceString(node.from + (embed ? 3 : 2), node.to - 2)
            const { target, anchor, shown: text } = partsOf(raw)
            if (!shown(node.from)) { out.push(Decoration.mark({ class: 'cm-wikilink-source' }).range(node.from, node.to)); return false }
            const to = target ? hooks.resolve(target) : null
            if (embed && to && PICTURE.test(to)) out.push(Decoration.replace({ widget: new PictureWidget(hooks.urlOf(to), target, text) }).range(node.from, node.to))
            else if (embed && to && /\.md$/i.test(to)) out.push(Decoration.replace({ widget: new NoteEmbedWidget(to, anchor, hooks) }).range(node.from, node.to))
            else out.push(Decoration.replace({ widget: new LinkWidget(text || (anchor ? `${target || ''}${target ? ' › ' : ''}${anchor.replace(/#/g, ' › ')}` : target), target, anchor, Boolean(target) && to === null, hooks) }).range(node.from, node.to))
            return false
          }
          case 'URL': {
            const address = doc.sliceString(node.from, node.to)
            if (/^https?:/i.test(address)) out.push(Decoration.mark({ class: 'cm-mdlink cm-mdlink--out', attributes: { title: address } }).range(node.from, node.to))
            return
          }
          case 'HashTag': {
            const tag = doc.sliceString(node.from + 1, node.to)
            out.push(Decoration.mark({ class: 'cm-hashtag', attributes: { 'data-tag': tag } }).range(node.from, node.to))
            return false
          }
          case 'TaskMarker': {
            if (shown(node.from)) out.push(Decoration.replace({ widget: new CheckWidget(/x/i.test(doc.sliceString(node.from, node.to)), node.from) }).range(node.from, node.to))
            return
          }
          case 'ListMark': {
            const mark = doc.sliceString(node.from, node.to)
            const task = node.node.parent?.getChild('Task')
            if ((mark === '-' || mark === '*' || mark === '+') && shown(node.from)) {
              out.push(task ? hidden.range(node.from, Math.min(node.to + 1, doc.lineAt(node.from).to)) : Decoration.replace({ widget: new BulletWidget() }).range(node.from, node.to))
            }
            return
          }
          case 'HorizontalRule':
            if (shown(node.from)) out.push(Decoration.replace({ widget: new RuleWidget() }).range(node.from, node.to))
            return
          case 'Blockquote': {
            const first = doc.lineAt(node.from)
            const callout = CALLOUT.exec(first.text)
            const end = doc.lineAt(node.to).number
            for (let n = first.number; n <= end; n++) {
              lineClass(doc.line(n).from, callout ? `cm-callout cm-callout--${callout[1].toLowerCase()}${n === first.number ? ' cm-callout__first' : ''}` : 'cm-quote')
            }
            if (callout && shown(first.from)) {
              const at = first.text.indexOf('[!')
              const close = first.text.indexOf(']', at)
              out.push(Decoration.replace({}).range(first.from + at, first.from + close + 1 + (callout[2] ? 1 : 0)))
              out.push(Decoration.mark({ class: 'cm-callout-title', attributes: { 'data-kind': callout[1] } }).range(first.from + close + 1, first.to))
            }
            return
          }
          case 'QuoteMark': {
            if (shown(node.from)) {
              const next = doc.sliceString(node.to, node.to + 1) === ' ' ? node.to + 1 : node.to
              out.push(hidden.range(node.from, next))
            }
            return
          }
          case 'FencedCode': {
            const a = doc.lineAt(node.from).number, b = doc.lineAt(node.to).number
            const first = doc.line(a), end = doc.line(b), fence = /^\s*(?:`{3,}|~{3,})\s*([\w+#.-]*)/.exec(first.text)
            const still = !view.hasFocus || !state.selection.ranges.some((r) => r.from <= end.to && r.to >= first.from)
            const quiet = still && fence !== null && b > a && /^\s*(`{3,}|~{3,})\s*$/.test(end.text)
            for (let n = a; n <= b; n++) {
              const edge = n === a ? ' cm-codeblock--first' : n === b ? ' cm-codeblock--last' : ''
              out.push(Decoration.line({ class: `cm-codeblock${edge}${quiet && edge ? ' cm-codeblock--edge' : ''}`, attributes: quiet && n === a && fence[1] ? { 'data-lang': fence[1] } : {} }).range(doc.line(n).from))
            }
            if (quiet) { if (first.to > first.from) out.push(hidden.range(first.from, first.to)); if (end.to > end.from) out.push(hidden.range(end.from, end.to)) }
            return false
          }
          default:
            return
        }
      },
    })
  }
  return Decoration.set(out, true)
}

function livePreview(hooks: NoteHooks) {
  return ViewPlugin.fromClass(class {
    decorations: DecorationSet
    constructor(view: EditorView) { this.decorations = decorate(view, hooks) }
    update(u: ViewUpdate) {
      if (u.docChanged || u.viewportChanged || u.selectionSet || u.focusChanged || syntaxTree(u.startState) !== syntaxTree(u.state)) this.decorations = decorate(u.view, hooks)
    }
  }, {
    decorations: (v) => v.decorations,
    eventHandlers: {
      mousedown: (e) => {
        const tag = (e.target as HTMLElement).closest('.cm-hashtag') as HTMLElement | null
        if (tag && (e.ctrlKey || e.metaKey)) { e.preventDefault(); hooks.tag(tag.dataset.tag ?? '') ; return true }
        // A link out of the vault opens as one inside it does; with Shift the cursor goes into its text.
        const out = (e.target as HTMLElement).closest<HTMLElement>('.cm-mdlink--out')
        if (out && e.button === 0 && !e.shiftKey && goOut(out.title)) { e.preventDefault(); return true }
        return false
      },
    },
  })
}

/** After `[[`: the vault's notes, by name and alias. */
function linkCompletions(hooks: NoteHooks) {
  return (context: CompletionContext): CompletionResult | null => {
    const before = context.matchBefore(/!?\[\[[^\]|#\n]*$/)
    if (!before) return null
    const typed = before.text.replace(/^!?\[\[/, '')
    const from = before.from + before.text.length - typed.length
    const closes = context.state.doc.sliceString(context.pos, context.pos + 2) === ']]'
    return {
      from,
      options: hooks.notes().flatMap((n) => [
        { label: n.title, detail: n.path.includes('/') ? n.path.slice(0, n.path.lastIndexOf('/')) : undefined, apply: closes ? n.link : `${n.link}]]`, type: 'text' },
        ...n.aliases.filter((a) => a.toLowerCase() !== n.title.toLowerCase()).map((a) => ({ label: a, detail: `${n.title}, by its alias`, apply: closes ? `${n.link}|${a}` : `${n.link}|${a}]]`, type: 'text' })),
      ]),
      validFor: /^[^\]|#\n]*$/,
    }
  }
}

const look = EditorView.theme({
  '&': { height: '100%', color: 'var(--d-color-text-primary)', backgroundColor: 'transparent', fontSize: 'var(--d-type-body-size, 1rem)' },
  '&.cm-focused': { outline: 'none' },
  '.cm-scroller': { fontFamily: 'var(--d-font-family-sans)', lineHeight: '1.65' },
  '.cm-content': { padding: 'var(--d-space-16) 0 30vh', caretColor: 'var(--d-color-text-primary)', maxWidth: '46rem', marginInline: 'auto' },
  '.cm-line': { padding: '0 var(--d-space-24)' },
  '.cm-cursor': { borderLeftColor: 'var(--d-color-text-primary)', borderLeftWidth: '2px' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection': { backgroundColor: 'var(--d-color-fill-selected)' },
  '.cm-panels, .cm-panels.cm-panels-top': { zIndex: '2', backgroundColor: 'transparent', color: 'inherit', border: 'none' },
  '.cm-selectionMatch': { backgroundColor: 'var(--d-color-fill-hover)' },
  '.cm-searchMatch': { backgroundColor: 'var(--d-color-fill-selected)', borderRadius: '2px' },
  '.cm-searchMatch.cm-searchMatch-selected': { backgroundColor: 'var(--d-color-caution-tint)' },
  '.cm-tooltip.cm-tooltip-autocomplete': { backgroundColor: 'var(--d-color-bg-overlay, var(--d-color-bg-raised))', border: 'var(--d-stroke-hairline) solid var(--d-color-border-default)', borderRadius: 'var(--d-radius-md)', fontFamily: 'var(--d-font-family-sans)' },
  '.cm-tooltip.cm-tooltip-autocomplete > ul': { maxHeight: '18rem', minWidth: '14rem', padding: 'var(--d-space-4)', fontFamily: 'inherit' },
  '.cm-tooltip.cm-tooltip-autocomplete > ul > li': { display: 'flex', alignItems: 'center', gap: 'var(--d-space-12)', height: '1.75rem', padding: '0 var(--d-space-8)', borderRadius: 'var(--d-radius-sm)' },
  '.cm-completionMatchedText': { textDecoration: 'none', fontWeight: 'var(--d-font-weight-semibold)' },
  '.cm-completionLabel': { flex: '1', overflow: 'hidden', textOverflow: 'ellipsis' },
  '.cm-tooltip-autocomplete ul li[aria-selected]': { backgroundColor: 'var(--d-color-fill-selected)', color: 'var(--d-color-text-primary)' },
  '.cm-completionDetail': { color: 'var(--d-color-text-tertiary)', marginInlineStart: '0', fontSize: 'var(--d-type-caption-size)', fontStyle: 'normal' },
})

/** Puts a mark on both sides of what is chosen, or takes it off again. */
function marked(mark: string) {
  return (v: EditorView): boolean => {
    v.dispatch(v.state.changeByRange((r) => {
      const n = mark.length, doc = v.state.doc
      if (doc.sliceString(r.from - n, r.from) === mark && doc.sliceString(r.to, r.to + n) === mark) return { changes: [{ from: r.from - n, to: r.from }, { from: r.to, to: r.to + n }], range: EditorSelection.range(r.from - n, r.to - n) }
      return { changes: [{ from: r.from, insert: mark }, { from: r.to, insert: mark }], range: EditorSelection.range(r.from + n, r.to + n) }
    }), { userEvent: 'input', scrollIntoView: true })
    return true
  }
}
/** The lines that are chosen become tasks; tasks are ticked, and unticked. */
function ticked(v: EditorView): boolean {
  const { doc, selection: { main } } = v.state
  const changes = []
  for (let n = doc.lineAt(main.from).number; n <= doc.lineAt(main.to).number; n++) {
    const line = doc.line(n), task = /^(\s*(?:[-*+]|\d+[.)])\s+\[)([^\]])\]/.exec(line.text), item = /^(\s*(?:[-*+]|\d+[.)])\s+)/.exec(line.text)
    if (task) changes.push({ from: line.from + task[1]!.length, to: line.from + task[1]!.length + 1, insert: task[2] === ' ' ? 'x' : ' ' })
    else if (item) changes.push({ from: line.from + item[1]!.length, insert: '[ ] ' })
    else changes.push({ from: line.from + /^\s*/.exec(line.text)![0].length, insert: '- [ ] ' })
  }
  v.dispatch({ changes, userEvent: 'input' })
  return true
}

/** What is let go in the note, or pasted: a thing of the vault becomes a link to it, a file of the computer is put beside the
    notes and shown. */
function takesThings(hooks: NoteHooks) {
  // Where what is on its way will stand: what is written meanwhile moves it along.
  const places = new Set<{ at: number }>()
  const files = (v: EditorView, list: File[], at: number) => {
    const place = { at }
    places.add(place)
    void (async () => {
      for (const f of list) {
        const link = await hooks.put?.(f)
        if (link) v.dispatch({ changes: { from: place.at, insert: `${link}\n` }, userEvent: 'input.drop' })
      }
    })().finally(() => places.delete(place))
  }
  return [EditorView.updateListener.of((u) => { if (u.docChanged) for (const p of places) p.at = u.changes.mapPos(p.at, 1) }), EditorView.domEventHandlers({
    drop: (e, v) => {
      const data = e.dataTransfer, at = v.posAtCoords({ x: e.clientX, y: e.clientY }) ?? v.state.selection.main.head
      if (!data) return false
      const thing = data.getData(DRAGGED), links = thing ? hooks.linkTo?.(thing) : null
      if (links?.length) { e.preventDefault(); e.stopPropagation(); const text = links.join(' '); v.dispatch({ changes: { from: at, insert: text }, selection: { anchor: at + text.length }, userEvent: 'input.drop' }); v.focus(); return true }
      if (!thing && data.files.length && hooks.put) { e.preventDefault(); e.stopPropagation(); files(v, [...data.files], at); return true }
      return false
    },
    paste: (e, v) => {
      const list = [...(e.clipboardData?.files ?? [])]
      if (!list.length || !hooks.put || e.clipboardData?.getData('text/plain')) return false
      e.preventDefault()
      files(v, list, v.state.selection.main.head)
      return true
    },
  })]
}

const REST_MS = 120

export interface NoteEditorProps {
  text: string
  readOnly: boolean
  /** Source: every mark shown, as the file holds it. */
  source: boolean
  hooks: NoteHooks
  onChange: (text: string) => void
  onSave: () => void
  flush?: RefObject<(() => void) | null>
  /** Writes words where the cursor is, in place of what is chosen; one step to be undone. */
  put?: RefObject<((words: string) => void) | null>
  /** A place in the text to go to once it is shown (a heading's line, a mention's place). A new object goes there again. */
  at?: { pos: number } | null
  /** The line that is written in. */
  onLine?: (line: number) => void
  /** Shows it as it reads, or as its source. */
  onSource?: () => void
}

export default function NoteEditor({ text, readOnly, source, hooks, onChange, onSave, flush, put, at, onLine, onSource }: NoteEditorProps) {
  const holder = useRef<HTMLDivElement>(null)
  const told = useRef({ onChange, onSave, hooks, onLine, onSource })
  told.current = { onChange, onSave, hooks, onLine, onSource }
  const view = useRef<EditorView | null>(null)
  useEffect(() => {
    const place = holder.current
    if (!place) return
    // The hooks through a ref: the editor is made once, and what they reach may change.
    const hooks: NoteHooks = {
      resolve: (t) => told.current.hooks.resolve(t),
      urlOf: (p) => told.current.hooks.urlOf(p),
      textOf: (p) => told.current.hooks.textOf(p),
      follow: (t, a, w) => told.current.hooks.follow(t, a, w),
      tag: (t) => told.current.hooks.tag(t),
      notes: () => told.current.hooks.notes(),
      linkTo: (d) => told.current.hooks.linkTo?.(d) ?? null,
      put: async (f) => (await told.current.hooks.put?.(f)) ?? null,
    }
    let rest: ReturnType<typeof setTimeout> | undefined
    let more = false
    const tell = () => {
      clearTimeout(rest)
      rest = undefined
      if (more) { more = false; told.current.onChange(made.state.doc.toString()) }
    }
    const made = new EditorView({
      parent: place,
      state: EditorState.create({
        doc: text,
        extensions: [
          history(),
          drawSelection(),
          highlightSelectionMatches(),
          finding(),
          markdown({ base: markdownLanguage, codeLanguages: languages, extensions: [wikiLinks, formulas, hashTags] }),
          syntaxHighlighting(codeHighlighter),
          source ? [] : [livePreview(hooks), drawnWhole(hooks), EditorView.focusChangeEffect.of((_, focus) => focused.of(focus))],
          autocompletion({ override: [linkCompletions(hooks)], icons: false }),
          closeBrackets(),
          look,
          placeholder('Write here. [[ leads to another note, # makes a tag.'),
          EditorView.lineWrapping,
          takesThings(hooks),
          EditorState.readOnly.of(readOnly),
          // Nor by a key or a tick of Demido's own.
          readOnly ? EditorState.changeFilter.of(() => false) : [],
          EditorState.tabSize.of(4),
          EditorView.contentAttributes.of({ 'aria-label': 'The note', spellcheck: 'true' }),
          // Each line begins at the side its own writing begins at.
          EditorView.perLineTextDirection.of(true),
          keymap.of([
            { key: 'Mod-s', preventDefault: true, run: () => { tell(); told.current.onSave(); return true } },
            { key: 'Mod-b', preventDefault: true, run: marked('**') },
            { key: 'Mod-i', preventDefault: true, run: marked('*') },
            { key: 'Mod-Enter', preventDefault: true, run: ticked },
            { key: 'Mod-e', preventDefault: true, run: () => { told.current.onSource?.(); return Boolean(told.current.onSource) } },
            ...markdownKeymap,
            ...searchKeymap,
            ...historyKeymap,
            indentWithTab,
            // Alt with an arrow goes back and forward in the window.
            ...defaultKeymap.filter((k) => !/^Alt-Arrow(Left|Right)$/.test(k.key ?? '')),
          ]),
          EditorView.updateListener.of((u) => {
            if (u.selectionSet || u.docChanged) told.current.onLine?.(u.state.doc.lineAt(u.state.selection.main.head).number)
            if (!u.docChanged) return
            if (rest === undefined) told.current.onChange(u.view.state.doc.toString())
            else more = true
            clearTimeout(rest)
            rest = setTimeout(tell, REST_MS)
          }),
        ],
      }),
    })
    view.current = made
    if (flush) flush.current = tell
    const write = (words: string) => { made.dispatch(made.state.replaceSelection(words), { scrollIntoView: true, userEvent: 'input.paste' }); tell(); made.focus() }
    if (put) put.current = write
    return () => {
      tell()
      if (flush?.current === tell) flush.current = null
      if (put?.current === write) put.current = null
      view.current = null
      made.destroy()
    }
  }, [source])
  // Sent to a place in the note: a heading, a mention.
  useEffect(() => {
    const v = view.current
    if (!v || !at) return
    const pos = Math.max(0, Math.min(at.pos, v.state.doc.length))
    v.dispatch({ selection: { anchor: pos }, effects: EditorView.scrollIntoView(pos, { y: 'center' }) })
    v.focus()
  }, [at])
  return <div ref={holder} className="vault__editor" data-holds="" data-source={source ? '' : undefined} />
}
