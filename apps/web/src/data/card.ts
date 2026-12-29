/* The graphics card's memory, as the core reads it: how much there is and how much is in use, by whatever uses it. */
import { useEffect, useState } from 'react'
import { coreGet, type CoreSystem } from './core'
import { useLocal } from './local-models'

/** In GB. */
export interface Card { name: string; total: number; used: number }

/** Read again whenever the list of models changed: that is when it moved. `null` with no card that says how full it is. */
export function useCard(): Card | null {
  const readAt = useLocal((s) => s.readAt)
  const [card, setCard] = useState<Card | null>(null)
  useEffect(() => {
    let alive = true
    coreGet<CoreSystem>('/system?fresh=true').then((sys) => {
      const g = sys.gpus.find((x) => x.vram_gb !== null && x.vram_used_gb !== null)
      if (alive) setCard(g ? { name: g.name, total: g.vram_gb!, used: g.vram_used_gb! } : null)
    }, () => {})
    return () => { alive = false }
  }, [readAt])
  return card
}
