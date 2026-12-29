/* The editor for a Pine script: CodeMirror 6 (MIT), with the words of the language told apart and the line of an error
   marked. The text is the window's: a script put in from elsewhere (a kept one, one a model wrote) replaces it, and Ctrl+Z
   brings back what was there. */
import { useEffect, useRef } from 'react'
import { EditorState, StateEffect, StateField } from '@codemirror/state'
import { Decoration, drawSelection, EditorView, highlightActiveLine, highlightActiveLineGutter, highlightSpecialChars, keymap, lineNumbers } from '@codemirror/view'
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands'
import { bracketMatching, StreamLanguage, syntaxHighlighting } from '@codemirror/language'
import { search, searchKeymap } from '@codemirror/search'
import { codeHighlighter } from '@/ui/code-highlighter'

const WORDS = new Set(['if', 'else', 'for', 'to', 'by', 'in', 'while', 'switch', 'break', 'continue', 'and', 'or', 'not', 'var', 'varip', 'import', 'export', 'method', 'type', 'enum', 'int', 'float', 'bool', 'string', 'color', 'const', 'simple', 'series', 'input'])
const pine = StreamLanguage.define<Record<string, never>>({
  name: 'pine',
  startState: () => ({}),
  token(s) {
    if (s.match(/^\/\/@.*/)) return 'meta'
    if (s.match(/^\/\/.*/)) return 'comment'
    if (s.match(/^"(?:[^"\\]|\\.)*"?/) || s.match(/^'(?:[^'\\]|\\.)*'?/)) return 'string'
    if (s.match(/^#[0-9a-fA-F]{6,8}\b/) || s.match(/^\d*\.?\d+(?:e[+-]?\d+)?/i)) return 'number'
    const word = s.match(/^[A-Za-z_]\w*/) as RegExpMatchArray | null
    if (word) {
      if (s.peek() === '.') return 'namespace'
      if (word[0] === 'true' || word[0] === 'false' || word[0] === 'na') return 'atom'
      if (WORDS.has(word[0])) return 'keyword'
      return s.match(/^\s*\(/, false) ? 'typeName' : 'variableName'
    }
    if (s.match(/^[-+*/%<>=!?:]+/)) return 'operator'
    s.next()
    return null
  },
  languageData: { commentTokens: { line: '//' } },
})

/** Which line an error is on; 0 for none. */
const markLine = StateEffect.define<number>()
const marked = StateField.define({
  create: () => Decoration.none,
  update(now, tr) {
    for (const e of tr.effects) if (e.is(markLine)) return e.value > 0 && e.value <= tr.state.doc.lines ? Decoration.set([Decoration.line({ class: 'mkr__wrong' }).range(tr.state.doc.line(e.value).from)]) : Decoration.none
    return now.map(tr.changes)
  },
  provide: (f) => EditorView.decorations.from(f),
})

const look = EditorView.theme({
  '&': { height: '100%', color: 'var(--d-color-text-primary)', fontSize: 'var(--d-type-code-size)' },
  '&.cm-focused': { outline: 'none' },
  '.cm-scroller': { fontFamily: 'var(--d-font-family-mono)', fontWeight: 'var(--d-font-weight-mono)', lineHeight: 'var(--d-type-code-leading)' },
  '.cm-content': { padding: 'var(--d-space-8) 0', caretColor: 'var(--d-color-text-primary)' },
  '.cm-line': { padding: '0 var(--d-space-16) 0 var(--d-space-8)' },
  '.cm-cursor': { borderLeftColor: 'var(--d-color-text-primary)', borderLeftWidth: '2px' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground': { backgroundColor: 'var(--d-color-fill-selected)' },
  '.cm-gutters': { backgroundColor: 'transparent', color: 'var(--d-color-text-tertiary)', border: 'none', paddingInlineStart: 'var(--d-space-8)' },
  '.cm-activeLine': { backgroundColor: 'var(--d-color-fill-hover)' },
  '.cm-activeLineGutter': { backgroundColor: 'transparent', color: 'var(--d-color-text-secondary)' },
  '.cm-matchingBracket, &.cm-focused .cm-matchingBracket': { backgroundColor: 'var(--d-color-fill-selected)' },
  '.cm-searchMatch': { backgroundColor: 'var(--d-color-fill-selected)' },
  '.cm-panels': { backgroundColor: 'var(--d-color-bg-raised)', color: 'var(--d-color-text-primary)' },
  '.cm-textfield': { backgroundColor: 'var(--d-color-fill-control)', border: 'var(--d-stroke-hairline) solid var(--d-color-border-default)', borderRadius: 'var(--d-radius-sm)' },
  '.cm-button': { backgroundImage: 'none', backgroundColor: 'var(--d-color-fill-control)', border: 'var(--d-stroke-hairline) solid var(--d-color-border-default)', borderRadius: 'var(--d-radius-sm)' },
})

export default function PineCode({ text, onText, onRun, wrong }: { text: string; onText: (t: string) => void; onRun: (text: string) => void; wrong: number }) {
  const holder = useRef<HTMLDivElement>(null)
  const view = useRef<EditorView | null>(null)
  const told = useRef({ onText, onRun })
  told.current = { onText, onRun }
  useEffect(() => {
    const v = new EditorView({
      parent: holder.current!,
      state: EditorState.create({
        doc: text,
        extensions: [
          lineNumbers(), highlightActiveLineGutter(), highlightSpecialChars(), history(), drawSelection(), bracketMatching(), highlightActiveLine(), search({ top: false }),
          pine, syntaxHighlighting(codeHighlighter), marked, look, EditorState.tabSize.of(4),
          EditorView.contentAttributes.of({ 'aria-label': 'The script' }),
          keymap.of([
            { key: 'Mod-Enter', preventDefault: true, run: (on) => { told.current.onRun(on.state.doc.toString()); return true } },
            ...searchKeymap, ...historyKeymap,
            // Tab indents; Escape, then Tab, leaves the editor (CodeMirror's own way out for the keyboard).
            indentWithTab, ...defaultKeymap,
          ]),
          EditorView.updateListener.of((u) => { if (u.docChanged) told.current.onText(u.state.doc.toString()) }),
        ],
      }),
    })
    view.current = v
    return () => { view.current = null; v.destroy() }
  }, [])
  useEffect(() => {
    const v = view.current
    if (v && v.state.doc.toString() !== text) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: text } })
  }, [text])
  useEffect(() => { view.current?.dispatch({ effects: markLine.of(wrong) }) }, [wrong, text])
  return <div ref={holder} className="mkr__code" />
}
