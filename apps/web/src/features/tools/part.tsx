/* A part of a page: a heading, what stands at its right, and what is under it; and what a list is told of the window it is
   in. Used by Tools, Apps and Changes. */
import { useEffect, useRef, type ReactNode } from 'react'
import { inFront } from '@/ui/keys'
import { useScreen } from '@/ui/screen'
import './part.css'

export function Part({ title, end, note, children }: { title: string; end?: ReactNode; note?: ReactNode; children: ReactNode }) {
  return (
    <section className="part">
      <header className="part__head"><h2 className="part__title">{title}</h2>{end}</header>
      {children}
      {note && <p className="part__note">{note}</p>}
    </section>
  )
}
/** A page's own room, inside `Main`. */
export const Inside = ({ children, wide }: { children: ReactNode; wide?: boolean }) => <div className="app-page"><div className={`app-page__inner parts${wide ? '' : ' app-page__inner--narrow'}`}>{children}</div></div>

/** First in a list that is searched: other words show the list from its top, where the best answers are. */
export function FromTop({ words }: { words: string }) {
  const here = useRef<HTMLSpanElement>(null)
  const was = useRef(words)
  useEffect(() => {
    if (was.current === words) return
    was.current = words
    here.current?.closest('.scr__scroll')?.scrollTo?.({ top: 0 })
  }, [words])
  return <span ref={here} hidden />
}
/** Beside `FromTop`: when a thing is removed, its page goes, and the keyboard's place with it. It goes on in the list,
    on the row that is open, else the first, else the search box. `left`: how many things there are. */
export function StayInList({ left }: { left: number }) {
  const here = useRef<HTMLSpanElement>(null)
  const was = useRef(left)
  useEffect(() => {
    const fewer = left < was.current
    was.current = left
    if (!fewer) return
    const t = setTimeout(() => {
      const column = here.current?.closest('.scr__col')
      const at = column?.ownerDocument.activeElement
      if (!column || !inFront(column) || (at && at !== column.ownerDocument.body)) return
      ;['.scr__scroll [data-item][aria-current]:not([aria-current="false"])', '.scr__scroll [data-item]', '.d-find input'].reduce<HTMLElement | null>((found, s) => found ?? column.querySelector<HTMLElement>(s), null)?.focus()
    }, 80)
    return () => clearTimeout(t)
  }, [left])
  return <span ref={here} hidden />
}
/** Only where one column shows at a time: what the page beside the list says already, where there is one. */
export const OnlyNarrow = ({ children }: { children: ReactNode }) => (useScreen().size === 'narrow' ? children : null)
