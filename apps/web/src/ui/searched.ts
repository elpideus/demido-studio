/* The words a list is searched for, where its address may bring them: `/models?q=vision`, from the search across all of
   Demido (DECISIONS I38). What is typed afterwards stays in the box: the address does not change with every letter. One
   thing opened from that search (`asked` in what the screen is told) ends the list's own, which could hide it. */
import { useEffect, useRef, useState, type RefObject } from 'react'
import { useLocation } from 'react-router'

export function useSearched(): [string, (q: string) => void] {
  const { search, key, state } = useLocation()
  const asked = new URLSearchParams(search).get('q')
  const [q, setQ] = useState(asked ?? '')
  const at = useRef(key)
  useEffect(() => {
    if (at.current === key) return
    at.current = key
    if (asked !== null) setQ(asked)
    else if ((state as { asked?: number } | null)?.asked) setQ('')
  }, [key, asked, state])
  return [q, setQ]
}

/** What the address asks for (`/characters/<id>`, `/settings/<category>/<id>`) in a page that shows it among others: it is
    brought into view, and shown for a moment, once each time it is asked for. The page's things say which they are with
    `data-thing`, or with another word for it. `drawn`: they are all there, no search hides one. */
export function useThingShown(page: RefObject<HTMLElement | null>, id: string | undefined, drawn: boolean, word = 'thing') {
  const { key } = useLocation()
  const shown = useRef('')
  useEffect(() => {
    const el = id && drawn && shown.current !== key ? [...(page.current?.querySelectorAll<HTMLElement>(`[data-${word}]`) ?? [])].find((e) => e.dataset[word] === id) : undefined
    if (!el) return
    el.scrollIntoView({ block: 'center' })
    el.setAttribute('data-shown', '')
    const done = setTimeout(() => { shown.current = key; el.removeAttribute('data-shown') }, 1600)
    return () => { clearTimeout(done); el.removeAttribute('data-shown') }
  }, [id, key, drawn, word, page])
}
