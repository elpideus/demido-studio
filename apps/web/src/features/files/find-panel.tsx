/* Finding in a text that is open, for the editor of files and that of notes: one line above the text, with how many there are,
   and a second one to replace, where the text can be written in. */
import { useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import { ArrowDown, ArrowUp, CaseSensitive, ChevronDown, ChevronRight, Regex, WholeWord, X } from 'lucide-react'
import { closeSearchPanel, findNext, findPrevious, getSearchQuery, replaceAll, replaceNext, search, SearchQuery, setSearchQuery } from '@codemirror/search'
import { runScopeHandlers, type EditorView, type Panel } from '@codemirror/view'
import { Button, Icon } from '@/ui'

const MOST = 9999
/** How many there are, and which of them is chosen. */
export function counted(view: EditorView, query: SearchQuery): { all: number; at: number } | null {
  if (!query.search || !query.valid) return null
  const { from, to } = view.state.selection.main
  let all = 0, at = 0
  const cursor = query.getCursor(view.state)
  for (let m = cursor.next(); !m.done && all < MOST; m = cursor.next()) { all++; if (m.value.from === from && m.value.to === to) at = all }
  return { all, at }
}

function Finder({ view, turn }: { view: EditorView; turn: number }) {
  const query = getSearchQuery(view.state), writable = !view.state.readOnly
  const [more, setMore] = useState(Boolean(query.replace))
  const [count, setCount] = useState<{ all: number; at: number } | null>(null)
  const field = useRef<HTMLInputElement>(null)
  // Counted when the typing rests: a long text is not read through at every letter.
  useEffect(() => { const later = window.setTimeout(() => setCount(counted(view, getSearchQuery(view.state))), 60); return () => window.clearTimeout(later) }, [view, turn])
  const set = (with_: Partial<{ search: string; replace: string; caseSensitive: boolean; regexp: boolean; wholeWord: boolean }>) => {
    view.dispatch({ effects: setSearchQuery.of(new SearchQuery({ search: query.search, replace: query.replace, caseSensitive: query.caseSensitive, regexp: query.regexp, wholeWord: query.wholeWord, literal: true, ...with_ })) })
  }
  const said = !query.search ? '' : !query.valid ? 'Not a pattern' : !count ? '' : !count.all ? 'None' : count.at ? `${count.at} of ${count.all}` : count.all >= MOST ? `Over ${MOST}` : String(count.all)
  const way = (label: string, icon: typeof X, on: boolean, name: 'caseSensitive' | 'wholeWord' | 'regexp') => <Button size="sm" variant="ghost" iconOnly pressed={on} aria-label={label} title={label} onClick={() => { set({ [name]: !on }); field.current?.focus() }}><Icon icon={icon} size="sm" /></Button>
  return (
    <div className="files__seek" role="search" aria-label="Find in this text" onKeyDown={(e) => {
      if (runScopeHandlers(view, e.nativeEvent, 'search-panel')) { e.preventDefault(); e.stopPropagation() }
    }}>
      <div className="files__seek-line">
        {writable && <Button size="sm" variant="ghost" iconOnly aria-label="Replace too" title="Replace too" aria-expanded={more} onClick={() => setMore(!more)}><Icon icon={more ? ChevronDown : ChevronRight} size="sm" /></Button>}
        <input ref={field} className="d-input" {...{ 'main-field': 'true' }} aria-label="Find" placeholder="Find" value={query.search} spellCheck={false} autoComplete="off" dir="auto" onChange={(e) => set({ search: e.target.value })}
          onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); e.stopPropagation(); (e.shiftKey ? findPrevious : findNext)(view) } }} />
        <span className="files__seek-said" role="status">{said}</span>
        <Button size="sm" variant="ghost" iconOnly aria-label="The one before" title="The one before (Shift+Enter)" disabled={!count?.all} onClick={() => findPrevious(view)}><Icon icon={ArrowUp} size="sm" /></Button>
        <Button size="sm" variant="ghost" iconOnly aria-label="The next one" title="The next one (Enter)" disabled={!count?.all} onClick={() => findNext(view)}><Icon icon={ArrowDown} size="sm" /></Button>
        {way('Large and small letters matter', CaseSensitive, query.caseSensitive, 'caseSensitive')}
        {way('Whole words', WholeWord, query.wholeWord, 'wholeWord')}
        {way('A pattern (regular expression)', Regex, query.regexp, 'regexp')}
        <span className="files__seek-gap" />
        <Button size="sm" variant="ghost" iconOnly aria-label="Close the search" title="Close the search (Escape)" onClick={() => { closeSearchPanel(view); view.focus() }}><Icon icon={X} size="sm" /></Button>
      </div>
      {writable && more && <div className="files__seek-line files__seek-line--more">
        <input className="d-input" aria-label="Replace with" placeholder="Replace with" value={query.replace} spellCheck={false} autoComplete="off" dir="auto" onChange={(e) => set({ replace: e.target.value })}
          onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); e.stopPropagation(); replaceNext(view) } }} />
        <Button size="sm" variant="ghost" disabled={!count?.all} onClick={() => replaceNext(view)}>Replace</Button>
        <Button size="sm" variant="ghost" disabled={!count?.all} onClick={() => replaceAll(view)}>Replace all</Button>
      </div>}
    </div>
  )
}

/** The search of an editor, with this panel above its text. */
export const finding = () => search({
  top: true,
  createPanel: (view): Panel => {
    const dom = document.createElement('div')
    dom.className = 'files__seek-panel'
    const root = createRoot(dom)
    let turn = 0
    const draw = () => root.render(<Finder view={view} turn={turn} />)
    draw()
    return {
      dom, top: true,
      // Drawn a moment after it is put there: then the keyboard goes into it.
      mount: () => { const go = (tries: number) => { const f = dom.querySelector<HTMLInputElement>('[main-field]'); if (f) { f.focus(); f.select() } else if (tries) window.requestAnimationFrame(() => go(tries - 1)) }; go(20) },
      update: (u) => { if (u.docChanged || u.selectionSet || u.transactions.some((t) => t.effects.some((e) => e.is(setSearchQuery)))) { turn++; draw() } },
      destroy: () => queueMicrotask(() => root.unmount()),
    }
  },
})
