/* Asking about the thing in front of the person (DECISIONS I26, I46): a chat, a mail, a file, a page, a chart. The core
   makes a session of its own for it, with the thing shown to its model as someone else's words.

   Each screen says here what it has in front, so that the place to ask can offer to take it along. It is an offer: the
   person takes it along with a press, sees it as long as it is, and can take it away again. */
import { useContext, useEffect } from 'react'
import { create } from 'zustand'
import { coreSend } from './core'
import { HoldContext } from './holds'
import { useLocal } from './local-models'
import { firstChosen } from './model-choices'
import { chosenModels, useProviders } from './providers'
import { readSession } from './real-sessions'

export type About =
  | { kind: 'chat'; named: string; title: string }
  | { kind: 'mail'; account: string; folder?: string; uid: number; validity?: number }
  | { kind: 'file'; place: string; path: string }
  | { kind: 'page'; owner: string }
  | { kind: 'chart'; symbol: string; interval: number }
/** Whatever can be asked about: also something a server gave (Tools), which is asked about there and never offered elsewhere. */
export type Askable = About | { kind: 'server'; server: string; uri?: string; prompt?: string; args?: Record<string, unknown> }
/** A thing with the name the person knows it by. */
export interface Thing { about: About; title: string }

/** The session each thing was asked about in, while the window is open. */
const asked = new Map<string, string>()
export const askedAbout = (about: Askable): string | null => asked.get(JSON.stringify(about)) ?? null

/** Asks about a thing in a session of its own, and gives its id. Its panel goes on in the same one. */
export async function askAbout(about: Askable, question: string, model: string | undefined): Promise<string> {
  const made = await coreSend<{ id: string }>('POST', '/ask', { about, question, model })
  asked.set(JSON.stringify(about), made.id)
  await readSession(made.id)
  return made.id
}

/** The model such a question goes to, the last one chosen for it, or the one new sessions begin with, or else the first: not Claude Code or OpenCode, which
    work with their own tools and could not read the thing. */
export const ASK_MODEL = 'demido.askModel'
export const readsThings = (id: string) => !id.startsWith('claude-code/') && !id.startsWith('opencode/')
export function askModel(): string | undefined {
  const all = [...(useLocal.getState().list?.models ?? []).map((m) => m.id), ...chosenModels(useProviders.getState().providers).map((m) => m.id)].filter(readsThings)
  let last: string | null = null
  try { last = localStorage.getItem(ASK_MODEL) } catch { /* the first, then */ }
  const usual = firstChosen()
  return all.find((id) => id === last) ?? all.find((id) => id === usual) ?? all[0]
}

/* ───────── what is in front ───────── */

/** By window, what its screen has in front. */
const useThings = create<Record<string, Thing | undefined>>(() => ({}))
/** A screen says what it has in front, or `null`. The last one said in a window is the one. */
export function useInFront(thing: Thing | null | undefined | false) {
  const win = useContext(HoldContext)
  const key = thing ? JSON.stringify(thing) : null
  useEffect(() => {
    if (win === null || !key) return
    const mine = JSON.parse(key) as Thing
    useThings.setState({ [win]: mine })
    return () => { if (useThings.getState()[win] === mine) useThings.setState({ [win]: undefined }) }
  }, [win, key])
}
export const useThingIn = (win: string | null | undefined) => useThings((s) => (win ? s[win] : undefined))
