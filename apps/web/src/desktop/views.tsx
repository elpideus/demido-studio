/* What opens in a window of its own without being an app (DECISIONS I45): a picture, a file, a large chart, what a server
   printed, a story, a call. Each can be moved, resized, snapped, put down, pinned and taken out of Demido as every other
   window, and stands with its app's windows in the dock.

   What is in one is drawn by the window itself, not by who opened it, so it stays when the chat it came from is closed or
   shows another. It is drawn from what is open now, so it is not there again after a restart. In the classic view, which
   has no windows, it is over the screen. */
import { useContext, useEffect, useLayoutEffect, useRef } from 'react'
import { create } from 'zustand'
import { HoldContext } from '@/data/holds'
import { Button, Dialog } from '@/ui'
import { entries, entryOf } from './entries'
import { close, openView, outside, useDesk, useViews, type View } from './store'
import './views.css'

export type { View, ViewKind } from './store'

/** The classic view: what is over the screen, the last on top. `null` on the desktop. */
const useOver = create<{ ids: string[] | null }>(() => ({ ids: null }))

/** Whether what is shown gets a window: not in the classic view. */
export const useHasWindows = () => useOver((s) => s.ids === null)

/** How many that are closed are still known: one a model closed can be put back (DECISIONS I44). */
const KEPT = 12
function keep(id: string, view: View) {
  const all = Object.entries(useViews.getState()).filter(([other, v]) => v && other !== id)
  const open = new Set(useDesk.getState().wins.map((w) => w.id))
  const closed = all.filter(([other]) => !open.has(other) && !useOver.getState().ids?.includes(other))
  useViews.setState(Object.fromEntries([...all.filter((one) => !closed.includes(one) || closed.indexOf(one) >= closed.length - KEPT), [id, view]]), true)
}

/** Shows something in a window of its own. `key`: what it is, so that the same thing asked for again comes to the front
    instead of opening twice. `from`: the window it was opened from, or `of`: the dock's entry it belongs to. Returns its window. */
export function show(view: View, key: string, from: string | null, of?: string): string {
  const over = useOver.getState().ids
  if (over) {
    const id = `over ${view.kind} ${key}`
    keep(id, view)
    useOver.setState({ ids: [...over.filter((o) => o !== id), id] })
    return id
  }
  const w = useDesk.getState().wins.find((x) => x.id === from)
  const id = openView(view.kind, key, of ?? w?.view?.of ?? (w && entryOf(w, entries())?.key) ?? '', view.at)
  keep(id, view)
  // It opens on the desktop, which may be behind the window it was asked from.
  if (w?.out && !outside.has(id)) window.focus()
  return id
}
/** The same, from the window this is drawn in. */
export function useShow(): (view: View, key: string) => string {
  const from = useContext(HoldContext)
  return (view, key) => show(view, key, from)
}

/** Gone, whoever ends it. */
function end(id: string) {
  useOver.setState((s) => ({ ids: s.ids?.filter((o) => o !== id) ?? null }))
  useDesk.setState((s) => (s.wins.some((w) => w.id === id) ? { wins: s.wins.filter((w) => w.id !== id) } : s))
  useViews.setState({ [id]: undefined })
}
const closeOver = (id: string) => { if (useViews.getState()[id]?.onClose?.() !== 'stay') useOver.setState((s) => ({ ids: s.ids?.filter((o) => o !== id) ?? null })) }

/** A window that is there for as long as this is drawn, and shows what it is given each time: for what changes from
    outside of it. Closed by the person, `onClose` says so, and who draws this stops. */
export function OwnWindow({ name, of, ...view }: View & { name: string; of?: string }) {
  const from = useContext(HoldContext)
  const now = useRef(view)
  now.current = view
  const at = useRef<string | null>(null)
  useLayoutEffect(() => {
    const id = show(now.current, name, from, of)
    at.current = id
    return () => { at.current = null; end(id) }
  }, [name, from, of])
  useLayoutEffect(() => { if (at.current) useViews.setState({ [at.current]: now.current }) })
  return null
}

/** What is shown says itself what its window is called, and what its bar holds: the next picture has another name. */
export function useHead(head: Partial<Pick<View, 'title' | 'tools'>>) {
  const id = useContext(HoldContext)
  useLayoutEffect(() => { if (id) useViews.setState((s) => (s[id] ? { [id]: { ...s[id], ...head } } : s)) })
}

/** Closes the window something is drawn in. */
export function useCloseHere(): () => void {
  const id = useContext(HoldContext)
  return () => { if (id) { if (useOver.getState().ids) closeOver(id); else close(id) } }
}

/** In the classic view: the last thing shown, over the screen. */
export function ViewsOver() {
  useEffect(() => { useOver.setState({ ids: [] }); return () => useOver.setState({ ids: null }) }, [])
  const id = useOver((s) => s.ids?.at(-1))
  const view = useViews((s) => (id ? s[id] : undefined))
  if (!id || !view) return null
  const shut = () => closeOver(id)
  return (
    <Dialog full open onOpenChange={(o) => !o && shut()} title={view.title} actions={<>{view.tools}<Button variant="primary" onClick={shut}>Close</Button></>}>
      <HoldContext.Provider value={id}><div className="view" data-kind={view.kind}>{view.body}</div></HoldContext.Provider>
    </Dialog>
  )
}
