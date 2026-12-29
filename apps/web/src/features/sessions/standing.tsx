/* Where a session stands, in a sign and a few words: what its model does this moment, that it waits for the person, or how
   the last thing said in it ended. The same in the list and on the desktop. */
import { useEffect } from 'react'
import { useNow, watchNow } from '@/data/desk'
import { holdsUp, phaseSaid } from '@/data/phase'
import { modelName, useProviders } from '@/data/providers'
import { useReal, type LastSaid } from '@/data/real-sessions'
import { ownWords } from '@/data/own-words'
import { stepSaid } from './said'

export interface Standing { sign: string; busy?: boolean; tone?: 'live' | 'caution' | 'danger'; said: string }

const ENDED: Record<string, Pick<Standing, 'sign' | 'tone'>> = { failed: { sign: 'task-failed', tone: 'danger' }, stopped: { sign: 'task-skipped' }, answering: { sign: 'task-running' } }

export function useStanding(id: string, model: string, last?: LastSaid | null): Standing {
  useEffect(() => watchNow(), [])
  const working = useNow((s) => s.now?.working.find((w) => w.session === id))
  const step = useNow((s) => s.doing[id])
  const phase = useNow((s) => s.phase[id])
  const name = useProviders((s) => modelName(model, s.providers))
  // The question of a session that is open is known at once; those of the others with the next word from the core.
  const asks = useReal((s) => Boolean(s.open[id]?.asking || s.open[id]?.plan))
  if (asks || working?.waits) return { sign: 'task-needs-input', tone: 'caution', said: 'Waits for your answer' }
  if (working) return { sign: 'task-running', busy: true, tone: 'live', said: phase && (holdsUp(phase) || (!step && phase.phase !== 'asking')) ? phaseSaid(phase, name) : step ? stepSaid(step) : `${name} is answering` }
  // Nothing said yet; or a core older than this window, which does not tell.
  if (!last) return { sign: last === null ? 'task-pending' : 'task-done', said: '' }
  return { ...(ENDED[last.state] ?? { sign: last.role === 'user' ? 'task-pending' : 'task-done' }), said: last.role === 'user' && last.text ? `You: ${ownWords(last.text)}` : last.text }
}
