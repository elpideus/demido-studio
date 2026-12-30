/* The boxes a page puts up and waits at (DECISIONS Z31): what it says, whether it may be left. They stand over the page, never
   over Demido, and say whose they are. */
import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import { Button } from '@/ui'
import type { Live, PageBox } from './live'

/** A box may come up just as the person presses or types something else: what they do in its first moment does not answer it. */
const DEAF = 500

const TITLES: Record<PageBox['kind'], (site: string) => string> = {
  alert: (site) => `${site} says`, confirm: (site) => `${site} asks`, prompt: (site) => `${site} asks`, beforeunload: () => 'Leave this page?',
}

export function BoxOver({ live, box }: { live: Live; box: PageBox }) {
  const [text, setText] = useState(box.written)
  const [noMore, setNoMore] = useState(false)
  const root = useRef<HTMLDivElement>(null)
  const came = useRef(Date.now())
  const leaving = box.kind === 'beforeunload'
  // It takes the keys from its page, and from nothing else the person writes in.
  useEffect(() => {
    const at = root.current?.ownerDocument.activeElement
    if (!at || at === root.current!.ownerDocument.body || root.current!.closest('.br-stage')!.contains(at)) (root.current!.querySelector('input[type="text"]') as HTMLElement ?? root.current!).focus()
  }, [])
  const answer = (yes: boolean) => { if (Date.now() - came.current >= DEAF) live.answer(yes, text, noMore) }
  const press = (e: KeyboardEvent) => {
    // Its keys are not the page's, nor the browser's.
    e.stopPropagation()
    if (e.nativeEvent.isComposing) return
    if (e.key === 'Escape') { e.preventDefault(); answer(false) }
    // On the box itself only where there is nothing to decide.
    else if (e.key === 'Enter' && ((e.target as HTMLElement).tagName === 'INPUT' || (e.target === root.current && box.kind === 'alert'))) { e.preventDefault(); answer(true) }
  }
  const title = TITLES[box.kind](box.site || 'The page')
  return (
    <div className="br-box__over" onMouseDown={(e) => { if (e.target === e.currentTarget) e.preventDefault() }}>
      <div ref={root} className="br-box" role="alertdialog" aria-label={title} aria-describedby={`br-box-${box.id}`} tabIndex={-1} onKeyDown={press}>
        <h2>{title}</h2>
        {box.inside && !leaving && <p className="br-box__inside">It is shown inside this page, and is not of the site at the top.</p>}
        <p id={`br-box-${box.id}`} className="br-box__said" dir="auto">{leaving ? 'What you wrote there may not be saved.' : box.said}</p>
        {box.kind === 'prompt' && <input type="text" className="d-input br-wide" aria-label="Your answer" value={text} spellCheck={false} autoComplete="off" onChange={(e) => setText(e.target.value)} />}
        {box.again && !leaving && <label className="d-check"><input type="checkbox" className="d-checkbox" checked={noMore} onChange={(e) => setNoMore(e.target.checked)} />No more boxes from this page</label>}
        <div className="br-box__ends">
          {box.kind !== 'alert' && <Button onClick={() => answer(false)}>{leaving ? 'Stay' : 'Cancel'}</Button>}
          <Button variant="primary" onClick={() => answer(true)}>{leaving ? 'Leave' : 'OK'}</Button>
        </div>
      </div>
    </div>
  )
}
