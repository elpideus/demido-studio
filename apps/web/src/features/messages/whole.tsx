/* Everything of one kind that a chat ever held (DECISIONS G69): its photos, files, links, voice messages. What is shown of
   the chat already is there at once; the whole of it is asked for when the person wants it, a page at a time: of Telegram
   and Discord, which have it all, or of what is on this computer. */
import { useRef, useState } from 'react'
import { coreGet } from '@/data/core'
import { Button, Glyph } from '@/ui'
import { chatPath, type Line } from './chat'

export interface FoundPage { lines: Line[]; more: boolean; total?: number | null; whole: boolean }
export const findPath = (account: string, chat: string, what: { kind?: string; q?: string; before?: string; topic?: string | null; everywhere?: boolean }) =>
  `${chatPath(account, chat)}/find?${new URLSearchParams(Object.entries(what).filter(([, v]) => v).map(([k, v]) => [k, String(v)]))}`

export interface Whole { lines: Line[]; total: number | null; state: 'here' | 'busy' | 'some' | 'all'; whole: boolean; problem: string | null; ask: () => void }

/** `here`: those of the chat that is shown, the newest first. */
export function useWhole(account: string, chat: string, kind: string, here: Line[]): Whole {
  const [got, setGot] = useState<FoundPage | null>(null)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const now = useRef(chat)
  now.current = chat
  const ask = async () => {
    if (busy) return
    setBusy(true); setProblem(null)
    try {
      const page = await coreGet<FoundPage>(findPath(account, chat, { kind, before: got?.lines.at(-1)?.id }))
      if (now.current === chat) setGot((was) => ({ ...page, total: page.total ?? was?.total, lines: [...(was?.lines ?? []), ...page.lines.filter((l) => !was?.lines.some((x) => x.id === l.id))] }))
    } catch (e) { setProblem((e as Error).message) }
    setBusy(false)
  }
  // What came since, and what is shown of the chat now, is before what was found.
  const lines = got ? [...here.filter((l) => l.at > (got.lines[0]?.at ?? 0) && !got.lines.some((x) => x.id === l.id)), ...got.lines] : here
  return { lines, total: got?.total ?? null, state: busy ? 'busy' : !got ? 'here' : got.more ? 'some' : 'all', whole: got?.whole ?? false, problem, ask: () => void ask() }
}

/** Under a list of them: how to have the others, and where they come from. `named`: what they are, "photos and videos". */
export function WholeMore({ of, named }: { of: Whole; named: string }) {
  if (of.problem) return <p className="about__none" role="alert">Not read. {of.problem} <Button size="sm" variant="ghost" onClick={of.ask}>Try again</Button></p>
  if (of.state === 'busy') return <p className="about__none" role="status"><Glyph name="task-running" busy /> Looking for {named}…</p>
  if (of.state === 'all') return of.lines.length ? (of.whole ? null : <p className="about__none">Those kept on this computer.</p>) : <p className="about__none">No {named} in this chat{of.whole ? '' : ' on this computer'}.</p>
  return <Button size="sm" variant="ghost" className="about__all" onClick={of.ask}>{of.state === 'here' ? `All ${named}` : 'Show more'}</Button>
}
