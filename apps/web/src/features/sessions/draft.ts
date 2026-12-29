/* What is in a session's message box and not sent yet, and text put into it from elsewhere in the window (the browser's
   marks, an app): added to what is being written there. Nothing is sent by it. */
import { create } from 'zustand'
import { setDraft, under } from '@/data/drafts'
import type { CorePicture } from '@/data/real-sessions'

export interface Said { text: string; plan: boolean; pictures: CorePicture[] }
export const NOTHING: Said = { text: '', plan: false, pictures: [] }
/** The name a session's words are kept under. */
export const placeOf = (session: string) => `session/${session}`

/** How often something was put into each session's box from elsewhere: a box that is shown then takes the keyboard. */
export const useInserted = create<Record<string, number>>(() => ({}))

export function insert(session: string, text: string) {
  setDraft<Said>(placeOf(session), NOTHING, (s) => ({ ...s, text: under(s.text, text) }))
  useInserted.setState((s) => ({ [session]: (s[session] ?? 0) + 1 }))
}
