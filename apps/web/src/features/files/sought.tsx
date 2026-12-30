/* What a search is doing, over what it found: how many files it looked at and where it is, with a way to stop it; and once it
   ended before it looked at everything, why, and how to go on. */
import { Button, Glyph } from '@/ui'
import { count, plural } from '@/ui/format'
import { nameOf, seen } from './kinds'
import type { Searching } from './listing'

export function Sought({ found }: { found: Searching }) {
  const { busy, looked, at, over, problem, rows } = found
  const n = plural(looked, 'file')
  if (problem) return <p className="files__sought" role="status"><span>The search ended early. {problem}</span></p>
  if (busy) return (
    <p className="files__sought" role="status">
      <Glyph name="task-running" busy /><span className="files__name">{looked ? `${n} looked at` : 'Looking'}{at ? `, now in ${seen(nameOf(at))}` : ''}</span>
      <Button size="sm" variant="ghost" onClick={found.stop}>Stop</Button>
    </p>
  )
  const why = over === 'many' ? `Only the first ${count(rows?.filter((r) => !r.said).length ?? 0)} are shown. One more word finds fewer.`
    : over === 'time' ? `${n} looked at in a minute, and there are more.` : over === 'files' ? `${n} looked at, and there are more. Go further in to search the rest.` : over === 'stopped' ? `Stopped after ${n}.` : null
  if (!why) return null
  return <p className="files__sought" role="status"><span>{why}</span>{(over === 'time' || over === 'stopped') && <Button size="sm" variant="ghost" onClick={found.longer}>{over === 'time' ? 'Look further' : 'Search again'}</Button>}</p>
}
