/* A note, in an editor that reads it as it will look (DECISIONS I9, research note 46): CodeMirror 6 with Markdown's
   grammar (Lezer) and Obsidian's own marks besides (`[[links]]`, `![[embeds]]`, `#tags`), and a live preview of
   Demido's own: away from the lines being written, the marks are hidden and what they mark is drawn as what it is
   (headings, emphasis, code, links that can be followed, tags, pictures and notes embedded, tasks that can be
   ticked, callouts, rules). Typing `[[` offers the vault's notes. Loaded the first time a note is opened. */
import { useEffect, useRef, type RefObject } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { EditorState, StateEffect, StateField, type Range } from '@codemirror/state'
import { Decoration, drawSelection, EditorView, keymap, ViewPlugin, WidgetType, type DecorationSet, type ViewUpdate } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands'
import { search, searchKeymap, highlightSelectionMatches } from '@codemirror/search'
import { syntaxHighlighting, syntaxTree } from '@codemirror/language'
import { languages } from '@codemirror/language-data'
import { markdown, markdownKeymap, markdownLanguage } from '@codemirror/lang-markdown'
import { autocompletion, closeBrackets, type CompletionContext, type CompletionResult } from '@codemirror/autocomplete'
import type { InlineContext, MarkdownConfig } from '@lezer/markdown'
import { tags } from '@lezer/highlight'
import { codeHighlighter } from '../../ui/code-highlighter'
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
}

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

/** The note's charts, each drawn in place of its text while the cursor is elsewhere. Kept apart from the rest of the
    preview: what stands for whole lines is the editor's state, not its view's. */
const charts = StateField.define<{ drawn: DecorationSet; focus: boolean }>({
  create: (state) => ({ drawn: chartsIn(state, false), focus: false }),
  update(was, tr) {
    const told = tr.effects.find((e) => e.is(focused))
    const focus = told ? (told.value as boolean) : was.focus
    if (!tr.docChanged && !tr.selection && focus === was.focus && syntaxTree(tr.startState) === syntaxTree(tr.state)) return was
    return { drawn: chartsIn(tr.state, focus), focus }
  },
  provide: (f) => EditorView.decorations.from(f, (v) => v.drawn),
})

function chartsIn(state: EditorState, focus: boolean): DecorationSet {
  const out: Range<Decoration>[] = []
  const { doc, selection } = state
  syntaxTree(state).iterate({
    enter: (node) => {
      if (node.name !== 'FencedCode') return
      const first = doc.lineAt(node.from), last = doc.lineAt(node.to)
      if (!/^\s*(`{3,}|~{3,})\s*mermaid\s*$/i.test(first.text) || last.number - first.number < 2) return false
      if (focus && selection.ranges.some((r) => r.from <= last.to && r.to >= first.from)) return false
      const source = doc.sliceString(first.to + 1, last.from - 1)
      if (source.trim()) out.push(Decoration.replace({ widget: new ChartWidget(source), block: true }).range(first.from, last.to))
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
  const body = text.replace(/^---\n[\s\S]*?\n---\n?/, '')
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
          case 'InlineCode': out.push(Decoration.mark({ class: 'cm-inline-code' }).range(node.from, node.to)); return
          case 'EmphasisMark':
          case 'StrikethroughMark':
            if (shown(node.from)) out.push(hidden.range(node.from, node.to))
            return
          case 'CodeMark':
            if (node.node.parent?.name === 'InlineCode' && shown(node.from)) out.push(hidden.range(node.from, node.to))
            return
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
            const { target, anchor } = partsOf(decodeURIComponent(address))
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
            for (let n = a; n <= b; n++) lineClass(doc.line(n).from, `cm-codeblock${n === a ? ' cm-codeblock--first' : ''}${n === b ? ' cm-codeblock--last' : ''}`)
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
        ...n.aliases.map((a) => ({ label: a, detail: `${n.title}, by its alias`, apply: closes ? `${n.link}|${a}` : `${n.link}|${a}]]`, type: 'text' })),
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
  '.cm-panels': { backgroundColor: 'var(--d-color-bg-raised)', color: 'var(--d-color-text-primary)' },
  '.cm-tooltip.cm-tooltip-autocomplete': { backgroundColor: 'var(--d-color-bg-overlay, var(--d-color-bg-raised))', border: 'var(--d-stroke-hairline) solid var(--d-color-border-default)', borderRadius: 'var(--d-radius-md)', fontFamily: 'var(--d-font-family-sans)' },
  '.cm-tooltip-autocomplete ul li[aria-selected]': { backgroundColor: 'var(--d-color-fill-selected)', color: 'var(--d-color-text-primary)' },
  '.cm-completionDetail': { color: 'var(--d-color-text-tertiary)', marginInlineStart: 'var(--d-space-8)', fontStyle: 'normal' },
})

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
  /** A place in the text to go to once it is shown (a heading's line, a mention's place). */
  at?: number | null
}

export default function NoteEditor({ text, readOnly, source, hooks, onChange, onSave, flush, at }: NoteEditorProps) {
  const holder = useRef<HTMLDivElement>(null)
  const told = useRef({ onChange, onSave, hooks })
  told.current = { onChange, onSave, hooks }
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
          search({ top: true }),
          markdown({ base: markdownLanguage, codeLanguages: languages, extensions: [wikiLinks, hashTags] }),
          syntaxHighlighting(codeHighlighter),
          source ? [] : [livePreview(hooks), charts, EditorView.focusChangeEffect.of((_, focus) => focused.of(focus))],
          autocompletion({ override: [linkCompletions(hooks)], icons: false }),
          closeBrackets(),
          look,
          EditorView.lineWrapping,
          EditorState.readOnly.of(readOnly),
          EditorState.tabSize.of(4),
          EditorView.contentAttributes.of({ 'aria-label': 'The note', spellcheck: 'true' }),
          keymap.of([
            { key: 'Mod-s', preventDefault: true, run: () => { tell(); told.current.onSave(); return true } },
            ...markdownKeymap,
            ...searchKeymap,
            ...historyKeymap,
            indentWithTab,
            ...defaultKeymap,
          ]),
          EditorView.updateListener.of((u) => {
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
    return () => {
      tell()
      if (flush?.current === tell) flush.current = null
      view.current = null
      made.destroy()
    }
  }, [source])
  // Sent to a place in the note: a heading, a mention.
  useEffect(() => {
    const v = view.current
    if (!v || at === null || at === undefined) return
    const pos = Math.max(0, Math.min(at, v.state.doc.length))
    v.dispatch({ selection: { anchor: pos }, effects: EditorView.scrollIntoView(pos, { y: 'center' }) })
    v.focus()
  }, [at])
  return <div ref={holder} className="vault__editor" />
}
