/* One search across all of Demido, as the core answers it (DECISIONS I38; `search_all.rs`): what things are called at
   once, what is in them a moment later. A search that is typed over is given up, and the core stops it. */
import { useEffect, useState } from 'react'
import { problemOf, type CoreProblem } from './core'

/** What the core searches, each by itself. */
export const PARTS = ['sessions', 'chats', 'mail', 'notes', 'files', 'models', 'characters', 'schedules', 'tools', 'apps', 'pages'] as const
export type Part = (typeof PARTS)[number]
export interface Opens { of?: string; among?: string; chat?: string; folder?: string; id?: string; line?: number; hit?: string }
export interface Hit {
  kind: 'session' | 'chat' | 'message' | 'mail' | 'note' | 'file' | 'folder' | 'place' | 'model' | 'character' | 'schedule' | 'tool' | 'app' | 'bookmark' | 'page'
  key: string; title: string; who: string | null; mine: boolean; within: string | null; text: string | null
  near: string[]; at: number | null; score: number; open: Opens
}
export interface Answer {
  hits: Hit[]
  /** How many there are, those not given included: of the chats in each account (`among`: its service), of the notes in
      each vault. `name`: what that is called, where there is more than one. */
  found: { part: Part; among: string | null; of: string | null; name: string | null; found: number }[]
  /** The parts that did not answer, or not whole. */
  missed: { part: Part; slow: boolean; why: string }[]
  /** Where more may be that is not kept here: a mail account's server. */
  elsewhere: { part: Part; of: string; name: string }[]
}

/** Between a letter and the search: names are asked for at once, what is in things once the person rests a moment. */
const NAMES_AFTER = 30
const ALL_AFTER = 170

async function ask(words: string, parts: Part[] | null, deep: boolean, most: number, signal: AbortSignal): Promise<Answer> {
  // Always by name: the core may know more parts than this window draws.
  const q = new URLSearchParams({ q: words, most: String(most), kinds: (parts ?? PARTS).join(',') })
  if (deep) q.set('deep', 'true')
  const res = await fetch(`/api/v1/search?${q}`, { signal, headers: { accept: 'application/json' } })
  if (!res.ok) throw await problemOf(res)
  return (await res.json()) as Answer
}

export interface Found {
  /** The words this is the answer to: while the person types on, those of a moment ago. */
  words: string
  /** What things are called, then what is in them too. */
  names: Answer | null
  all: Answer | null
  /** Why it could not be searched, for a person. */
  failed: string | null
}
const NOTHING: Found = { words: '', names: null, all: null, failed: null }

/** The core's answer to some words. `parts`: only these, and null for all of them; an empty list asks nothing. `again`
    counts up to ask once more. */
export function useSearchAll(words: string, parts: Part[] | null, { deep = true, most = 5, again = 0 } = {}): Found {
  const [found, setFound] = useState<Found>(NOTHING)
  const only = parts?.join(',') ?? null
  useEffect(() => {
    if (!words || only === '') { setFound(NOTHING); return }
    const stop = new AbortController()
    const list = only === null ? null : (only.split(',') as Part[])
    const run = (inside: boolean) => () => {
      ask(words, list, inside, most, stop.signal).then(
        (a) => { if (!stop.signal.aborted) setFound((f) => ({ words, names: inside ? (f.words === words ? f.names : null) : a, all: f.words === words ? (inside ? a : f.all) : inside ? a : null, failed: null })) },
        (e: unknown) => {
          // The names alone not coming is no fault yet: the whole answer has them too.
          if (stop.signal.aborted || (deep && !inside)) return
          setFound((f) => ({ words, names: f.words === words ? f.names : null, all: null, failed: (e as CoreProblem).status ? (e as Error).message : 'Demido is not answering.' }))
        },
      )
    }
    const timers = [setTimeout(run(false), NAMES_AFTER), ...(deep ? [setTimeout(run(true), ALL_AFTER)] : [])]
    return () => { timers.forEach(clearTimeout); stop.abort() }
  }, [words, only, deep, most, again])
  return found
}
