/* What an address asks for beside where it is: words to look for (`/models?q=vision`), a chat and its message. It comes from
   the search across all of Demido (DECISIONS I38), a notice or a link, and is done once. */
import { useEffect, useRef, useState, type RefObject } from 'react'
import { useLocation, useNavigate } from 'react-router'

export interface Asked { get: (name: string) => string | null; /** What the screen was told beside the address. */ state: unknown }

/** What the address asks for under these names, once: the address is then the plain one of the place, so that a window that
    comes back, a page loaded again and the way back do not ask it again. Asked for once more, it is another one. `null`
    where the person came here, or went on, without asking. `place`: the plain address, where it is not simply this one
    without what it asks. */
export function useAsked(names: readonly string[], place?: string): Asked | null {
  const navigate = useNavigate()
  const { pathname, search, hash, state, key } = useLocation()
  const all = new URLSearchParams(search), asks = names.some((n) => all.has(n))
  const read = (): Asked | null => (asks ? { get: (n) => all.get(n), state } : null)
  const [asked, setAsked] = useState(read)
  const [at, setAt] = useState(key)
  /** The next place is this one, plain. */
  const plain = useRef(false)
  if (at !== key) {
    setAt(key)
    if (asks || !plain.current) setAsked(read)
  }
  useEffect(() => {
    plain.current = asks
    if (!asks) return
    const rest = new URLSearchParams(search)
    names.forEach((n) => rest.delete(n))
    void navigate({ pathname: place ?? pathname, search: rest.toString(), hash }, { replace: true })
  }, [key])
  return asked
}

/** The words a list is searched for. What is typed afterwards stays in the box: the address does not change with every
    letter. One thing opened from the search across all of Demido (`asked` in what the screen is told) ends the list's own,
    which could hide it. `also`: what else the address may ask for with them. */
export function useSearched(...also: string[]): [string, (q: string) => void, Asked | null] {
  const asked = useAsked(['q', ...also])
  const { key, state } = useLocation()
  const [q, setQ] = useState(asked?.get('q') ?? '')
  const heard = useRef(asked), at = useRef(key)
  useEffect(() => {
    if (asked && asked !== heard.current) setQ(asked.get('q') ?? '')
    else if (at.current !== key && (state as { asked?: number } | null)?.asked) setQ('')
    heard.current = asked
    at.current = key
  }, [asked, key, state])
  return [q, setQ, asked]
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
