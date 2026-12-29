/* What the desktop app tells its page (DECISIONS F49): that its key for the whole computer was pressed, and how that key
   stands. The page can ask nothing of the app; it only listens. */
import { create } from 'zustand'
import { toast } from './toasts'

/** `by`: the system keeps the key, and this is what it calls it. `by_hand`: the person just chose it. */
export interface AskKey { state: 'off' | 'asking' | 'on' | 'refused'; key?: string; by?: string; why?: string; by_hand?: boolean }
const known = () => (window as { __DEMIDO_ASK_KEY__?: AskKey }).__DEMIDO_ASK_KEY__ ?? null
export const useAskKey = create<{ at: AskKey | null }>(() => ({ at: known() }))
export const askKeyRefused = (at: AskKey) => `Your system did not give Demido the key ${at.key?.replaceAll('+', ' + ') ?? ''}: ${at.why?.replace(/\.$/, '') || 'it did not say why'}. Another one may work.`

/** Listens to the app. `ask`: opens the place to ask, in the layout in use. */
export function watchShell(ask: () => void): () => void {
  const stands = () => {
    const at = known()
    useAskKey.setState({ at })
    // Said once, to who just chose it; after that it stands under the setting.
    if (at?.state === 'refused' && at.by_hand) toast(askKeyRefused(at), undefined, 'task-failed')
  }
  useAskKey.setState({ at: known() })
  window.addEventListener('demido:ask-key', stands)
  window.addEventListener('demido:ask', ask)
  return () => { window.removeEventListener('demido:ask-key', stands); window.removeEventListener('demido:ask', ask) }
}
