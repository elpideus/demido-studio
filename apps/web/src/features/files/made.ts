/* What models made, in every session: the core keeps it by session, so each session that has some is asked, a few at a time,
   and asked again only when it has more. */
import { useEffect, useMemo, useState } from 'react'
import { listArtifacts, type Artifact } from '@/data/artifacts'
import { readSessions, useReal, type CoreSession } from '@/data/real-sessions'

const AT_ONCE = 6
const known = new Map<string, { of: string; list: Artifact[] }>()
const lists = new Set<() => void>()
const newest = (list: Artifact[]) => [...list].sort((a, b) => b.updated_at - a.updated_at)

/** One of a session's things has a new version, made here: what is listed of that session is read again. */
export async function madeAnew(session: string): Promise<void> {
  const was = known.get(session)
  if (!was) return
  const list = await listArtifacts(session).catch(() => null)
  if (list) { known.set(session, { of: was.of, list: newest(list) }); for (const tell of lists) tell() }
}

/** The sessions models made something in, the last used first; how many things there are in all. */
export function useMakers(): { sessions: CoreSession[] | null; count: number } {
  const list = useReal((s) => s.list)
  useEffect(() => { if (!useReal.getState().list) void readSessions() }, [])
  return useMemo(() => {
    const sessions = list?.filter((s) => (s.artifacts ?? 0) > 0).sort((a, b) => b.updated_at - a.updated_at) ?? null
    return { sessions, count: sessions?.reduce((n, s) => n + (s.artifacts ?? 0), 0) ?? 0 }
  }, [list])
}

/** Every made thing, by session. A session not read yet has none. `failed`: how many could not be read. */
export function useMade(sessions: CoreSession[] | null, on: boolean) {
  const [, again] = useState(0)
  const [failed, setFailed] = useState(0)
  useEffect(() => { const tell = () => again((n) => n + 1); lists.add(tell); return () => { lists.delete(tell) } }, [])
  const of = (s: CoreSession) => `${s.artifacts}:${s.updated_at}`
  const key = sessions?.map((s) => s.id + of(s)).join() ?? ''
  useEffect(() => {
    if (!on || !sessions) return
    let alive = true
    const line = sessions.filter((s) => known.get(s.id)?.of !== of(s))
    let bad = 0
    const work = async () => {
      for (let s = line.shift(); s && alive; s = line.shift()) {
        const mark = of(s)
        await listArtifacts(s.id).then((list) => { known.set(s!.id, { of: mark, list: newest(list) }) }, () => { bad++ })
        if (alive) again((n) => n + 1)
      }
    }
    void Promise.all(Array.from({ length: AT_ONCE }, work)).then(() => { if (alive) setFailed(bad) })
    return () => { alive = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on, key])
  return { of: (s: CoreSession) => known.get(s.id)?.list ?? null, failed }
}
