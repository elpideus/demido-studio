/* The way to Demido from anywhere (DECISIONS I46). One key opens the place to ask: the box of the layout in use, the talk's
   own window, or, in a window taken out of Demido and in the classic view, a small panel over what is there. The same key
   again puts it out of the way. */
import { createContext } from 'react'
import { create } from 'zustand'
import { useTalk } from '@/data/desk'
import { close, focus, isTalk, open, outside, useDesk } from './store'
import { isSlim } from './themes'

/** `apart`: in the panel layout, the talk is in a window of its own. `inside`: the window out of Demido that has the place to
    ask in it. `voice`: the next box to be shown starts listening. */
export const useAsking = create<{ apart: boolean; inside: string | null; voice: boolean }>(() => ({ apart: false, inside: null, voice: false }))

/** How the talk's parts go somewhere: a window on the desktop, the one screen of the classic view. */
export const GoContext = createContext<(path: string) => void>((path) => void open(path))

const talkWin = () => useDesk.getState().wins.find(isTalk)
/** Shows the talk on the desktop, and brings its window to the front where it has one. It is in one place: no longer in a
    window out of Demido. */
export function showTalk() {
  if (!useTalk.getState().open) useTalk.setState({ open: true })
  if (useAsking.getState().inside) useAsking.setState({ inside: null })
  const w = talkWin()
  if (!w) return
  focus(w.id)
}
export const hideTalk = () => { useTalk.setState({ open: false }); useAsking.setState({ inside: null }) }
/** Demido's mark: shows the talk; pressed while it is in front, puts it away. */
export function pressTalk() {
  if (!talkInFront()) return showTalk()
  close(talkWin()!.id)
}
function talkInFront(): boolean {
  const w = talkWin()
  if (!w || w.minimized) return false
  return Boolean(w.out) || !useDesk.getState().wins.some((o) => o.z > w.z && !o.minimized && !o.out)
}

type Where = 'dock' | 'bar' | 'panel' | 'classic'
const BOX: Record<Where, string> = { dock: '.me-talkwin [data-askbox]', bar: '.dock [data-askbox]', panel: '.me-panel [data-askbox]', classic: '.me-askover [data-askbox]' }
/** The key for it. `showPanel`: of the panel layout. `voice`: and listens at once. `stays`: only opens, as the key for the
    whole computer does: whoever comes from another program wants to ask. */
export function askFromAnywhere(at: Where, showPanel: (on: boolean) => void, voice = false, stays = voice) {
  const say = () => { if (voice) useAsking.setState({ voice: true }) }
  const go = (find: () => HTMLElement | null | undefined) => { say(); requestAnimationFrame(() => find()?.focus()) }
  if (at === 'classic') {
    if (useTalk.getState().open && !stays) return hideTalk()
    useTalk.setState({ open: true })
    return go(() => document.querySelector<HTMLElement>(BOX.classic))
  }
  if (at === 'panel' && !useAsking.getState().apart) {
    const there = document.querySelector<HTMLElement>(BOX.panel)
    if (there && document.activeElement === there && !stays) {
      // As Escape in it does: beside the windows the panel itself stays, over them it goes.
      there.blur()
      hideTalk()
      if (isSlim()) showPanel(false)
      return
    }
    showPanel(true)
    return go(() => document.querySelector<HTMLElement>(BOX.panel))
  }
  const inBar = at === 'bar' ? document.querySelector<HTMLElement>(BOX.bar) : null
  if (inBar) {
    if (document.activeElement !== inBar || stays) return go(() => inBar)
    inBar.blur()
    return hideTalk()
  }
  if (talkInFront() && !stays) return close(talkWin()!.id)
  showTalk()
  go(() => { const w = talkWin(); return ((w && outside.get(w.id)?.document) ?? document).querySelector<HTMLElement>(BOX.dock) })
}
/** The same key in a window out of Demido: there, where the person is. */
export function askInside(win: string, voice = false) {
  const w = useDesk.getState().wins.find((x) => x.id === win), d = outside.get(win)?.document
  if (!w || !d) return
  // The talk itself is out: its box, or away with it.
  const own = isTalk(w)
  if (own ? d.activeElement?.matches('[data-askbox]') && !voice : useAsking.getState().inside === win && !voice) return own ? close(win) : hideTalk()
  if (!own) { useAsking.setState({ inside: win }); useTalk.setState({ open: true }) }
  if (voice) useAsking.setState({ voice: true })
  requestAnimationFrame(() => d.querySelector<HTMLElement>('[data-askbox]')?.focus())
}
