/* A screen is drawn once it is known what is behind the window. Until a core has answered, a screen would show either
   nothing of the person's or, in the preview's, things made up for show: so it waits, and says so when that takes a
   while. A computer busy loading a model, or a phone on a slow network, is the usual reason. */
import type { ReactNode } from 'react'
import { useCore } from '@/data/core'
import { Glyph } from '@/ui'

/** What is said wherever the core does not answer. */
export const NOT_ANSWERING = 'Demido is not answering. Trying again…'

export function Known({ children }: { children: ReactNode }) {
  const core = useCore()
  if (core.state === 'looking') return core.slow ? <p className="app-empty" role="status"><Glyph name="task-running" busy /> {NOT_ANSWERING}</p> : null
  // Not signed in: the way in is above, and nothing of anyone's is below it.
  if (core.state === 'locked') return null
  return children
}
