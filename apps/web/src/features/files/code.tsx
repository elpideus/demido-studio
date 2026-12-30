/* A file's text, in an editor: CodeMirror 6 (MIT). Its language is found from its name and loaded only when
   a file of it is opened; a name it does not know is plain text.

   Highlighting has colours (DECISIONS Q7), the brand's code tokens, given by the same classes as code in an
   answer (ui/code-highlighter.ts; the colours are in app.css). */
import { useEffect, useRef, type RefObject } from 'react'
import { Compartment, EditorState } from '@codemirror/state'
import { drawSelection, EditorView, highlightActiveLine, highlightActiveLineGutter, highlightSpecialChars, keymap, lineNumbers } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands'
import { gotoLine, highlightSelectionMatches, openSearchPanel, searchKeymap } from '@codemirror/search'
import { bracketMatching, indentOnInput, LanguageDescription, syntaxHighlighting } from '@codemirror/language'
import { languages } from '@codemirror/language-data'
import { codeHighlighter } from '../../ui/code-highlighter'
import { finding } from './find-panel'

const look = EditorView.theme({
  '&': { height: '100%', color: 'var(--d-color-text-primary)', backgroundColor: 'transparent', fontSize: 'var(--d-type-code-size)' },
  '&.cm-focused': { outline: 'none' },
  '.cm-scroller': { fontFamily: 'var(--d-font-family-mono)', fontWeight: 'var(--d-font-weight-mono)', lineHeight: 'var(--d-type-code-leading)' },
  '.cm-content': { padding: 'var(--d-space-16) 0', caretColor: 'var(--d-color-text-primary)' },
  '.cm-line': { padding: '0 var(--d-space-16) 0 var(--d-space-8)' },
  '.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--d-color-text-primary)', borderLeftWidth: '2px' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection': { backgroundColor: 'var(--d-color-fill-selected)' },
  '.cm-gutters': { backgroundColor: 'transparent', color: 'var(--d-color-text-tertiary)', border: 'none', paddingInlineStart: 'var(--d-space-8)' },
  '.cm-activeLine': { backgroundColor: 'var(--d-color-fill-hover)' },
  '.cm-activeLineGutter': { backgroundColor: 'transparent', color: 'var(--d-color-text-secondary)' },
  '.cm-matchingBracket, &.cm-focused .cm-matchingBracket': { backgroundColor: 'var(--d-color-fill-selected)', outline: 'var(--d-stroke-hairline) solid var(--d-color-border-strong)' },
  '.cm-nonmatchingBracket, &.cm-focused .cm-nonmatchingBracket': { color: 'var(--d-color-danger-base)' },
  '.cm-selectionMatch': { backgroundColor: 'var(--d-color-fill-hover)' },
  '.cm-searchMatch': { backgroundColor: 'var(--d-color-fill-selected)', outline: 'var(--d-stroke-hairline) solid var(--d-color-border-strong)' },
  '.cm-searchMatch.cm-searchMatch-selected': { backgroundColor: 'var(--d-color-caution-tint)' },
  '.cm-panels, .cm-panels.cm-panels-top': { backgroundColor: 'transparent', color: 'inherit', border: 'none' },
})

/** How long typing rests before the rest of the window hears of it again: a long file is not read out at
    every key. The first key of a burst is told at once, so that an edit is known from its start. */
const REST_MS = 120

export interface CodeProps {
  /** The file's name, which says its language. */
  name: string
  /** The text it opens with. The editor keeps its own from then on: give it a new `key` to start again. */
  text: string
  readOnly: boolean
  /** Long lines are wrapped: for prose (Markdown and plain text), not for code. */
  wrap: boolean
  onChange: (text: string) => void
  onSave: () => void
  /** Set to a call that tells what was typed and not yet told, at once: a save makes it first. */
  flush?: RefObject<(() => void) | null>
  /** Where the writing is: the line and the column, and how many letters are chosen. */
  onAt?: (line: number, column: number, chosen: number) => void
  /** What the menu of the file can ask of its editor. */
  asks?: RefObject<{ find: () => void; line: () => void } | null>
  /** A line to be at, and the words in it to choose: what a search found. */
  goTo?: { line: number; hit?: string } | null
}

export default function Code({ name, text, readOnly, wrap, onChange, onSave, flush, onAt, asks, goTo }: CodeProps) {
  const holder = useRef<HTMLDivElement>(null)
  const told = useRef({ onChange, onSave, onAt })
  told.current = { onChange, onSave, onAt }
  const wrapping = useRef<{ view: EditorView; part: Compartment } | null>(null)
  useEffect(() => { const w = wrapping.current; w?.view.dispatch({ effects: w.part.reconfigure(wrap ? EditorView.lineWrapping : []) }) }, [wrap])
  useEffect(() => {
    const place = holder.current
    if (!place) return
    const language = new Compartment(), lines = new Compartment()
    let rest: ReturnType<typeof setTimeout> | undefined
    // Typed since the window last heard.
    let more = false
    const tell = () => {
      clearTimeout(rest)
      rest = undefined
      if (more) { more = false; told.current.onChange(view.state.doc.toString()) }
    }
    const view = new EditorView({
      parent: place,
      state: EditorState.create({
        doc: text,
        extensions: [
          lineNumbers(),
          highlightActiveLineGutter(),
          highlightSpecialChars(),
          history(),
          drawSelection(),
          indentOnInput(),
          bracketMatching(),
          highlightActiveLine(),
          highlightSelectionMatches(),
          finding(),
          syntaxHighlighting(codeHighlighter),
          look,
          language.of([]),
          lines.of(wrap ? EditorView.lineWrapping : []),
          EditorState.readOnly.of(readOnly),
          EditorState.tabSize.of(2),
          EditorView.contentAttributes.of({ 'aria-label': `${name}, its text${readOnly ? ', not editable here' : ''}` }),
          keymap.of([
            { key: 'Mod-s', preventDefault: true, run: () => { tell(); told.current.onSave(); return true } },
            ...searchKeymap,
            ...historyKeymap,
            // Tab indents; Escape, then Tab, leaves the editor (CodeMirror's own way out for the keyboard).
            indentWithTab,
            ...defaultKeymap,
          ]),
          EditorView.updateListener.of((u) => {
            if (u.selectionSet && told.current.onAt) {
              const { head, from, to } = u.state.selection.main, line = u.state.doc.lineAt(head)
              told.current.onAt(line.number, head - line.from + 1, to - from)
            }
            if (!u.docChanged) return
            if (rest === undefined) told.current.onChange(u.view.state.doc.toString())
            else more = true
            clearTimeout(rest)
            rest = setTimeout(tell, REST_MS)
          }),
        ],
      }),
    })
    if (flush) flush.current = tell
    wrapping.current = { view, part: lines }
    if (asks) asks.current = { find: () => { view.focus(); openSearchPanel(view) }, line: () => { view.focus(); gotoLine(view) } }
    const found = LanguageDescription.matchFilename(languages, name)
    let alive = true
    found?.load().then((support) => { if (alive) view.dispatch({ effects: language.reconfigure(support) }) }, () => {})
    return () => {
      alive = false
      // What was typed last is not lost to the rest.
      tell()
      if (flush?.current === tell) flush.current = null
      if (wrapping.current?.view === view) wrapping.current = null
      if (asks) asks.current = null
      view.destroy()
    }
    // The editor is made once for a file; a new file, or starting again, is a new `key`.
  }, [])
  useEffect(() => {
    const view = wrapping.current?.view
    if (!view || !goTo) return
    const line = view.state.doc.line(Math.max(1, Math.min(view.state.doc.lines, goTo.line)))
    const at = goTo.hit ? line.text.toLocaleLowerCase().indexOf(goTo.hit.toLocaleLowerCase()) : -1
    const from = line.from + Math.max(0, at), to = at < 0 ? from : Math.min(line.to, from + goTo.hit!.length)
    view.dispatch({ selection: { anchor: from, head: to }, effects: EditorView.scrollIntoView(from, { y: 'center' }) })
  }, [goTo])
  return <div ref={holder} className="files__edit files__code" data-holds="" />
}
