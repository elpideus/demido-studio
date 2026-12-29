/* A screen is drawn once the core has answered: until then it would have nothing of the person's to show. Until that is
   known there is nothing, and when it takes a while the outline of a page; why, the card at the top says (away.tsx). */
import type { ReactNode } from 'react'
import { useCore } from '@/data/core'
import { Skeleton } from '@/ui'

/** What is said wherever the core does not answer. */
export const NOT_ANSWERING = 'Demido is not answering. Trying again…'

export function Known({ children }: { children: ReactNode }) {
  const core = useCore()
  if (core.state === 'looking') return core.slow ? <div className="app-page"><div className="app-page__inner app-page__inner--narrow"><Skeleton /></div></div> : null
  // Not signed in: the way in is over everything (gate.tsx), and nothing of anyone's is under it.
  if (core.state === 'locked') return null
  return children
}
