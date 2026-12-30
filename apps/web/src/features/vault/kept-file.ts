/* A file that is saved as it is written, and is not a note: a canvas. Saved a moment after the last change, over the version
   that was read; when something else wrote it meanwhile, the person chooses. What is not saved is kept with the other edits
   (data/session-files.ts), so that it outlives the page, and goes along when the file is moved. */
import { useCallback, useEffect, useRef, useState } from 'react'
import { CoreProblem } from '@/data/core'
import { useHolds } from '@/data/holds'
import { draftKey, readText, sameText, saveText, useDrafts, useFolderTick, whyRead } from '@/data/session-files'
import { writing } from '@/features/files/ops'

const REST_MS = 900
export interface KeptFile {
  /** What to show now; another `n` when it is to be drawn anew: it was read again. */
  text: { text: string; n: number } | null
  problem: string | null
  state: '' | 'Not saved' | 'Saving…'
  /** Something else wrote it since. */
  changed: boolean
  refused: string | null
  write: (text: string) => void
  save: (over?: boolean) => Promise<void>
  takeDisk: () => void
  again: () => void
}
export function useKeptFile(where: string, path: string): KeptFile {
  const key = draftKey(where, path), tick = useFolderTick(where)
  const [text, setText] = useState<{ text: string; n: number } | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [state, setState] = useState<KeptFile['state']>('')
  const [changed, setChanged] = useState(false), [refused, setRefused] = useState<string | null>(null)
  const version = useRef<string | null>(null), only = useRef<string | null>(null), now = useRef(''), dirty = useRef(false), rest = useRef<number | undefined>(undefined), flying = useRef<Promise<void> | null>(null)
  useHolds(() => (dirty.current ? 'typed' : null))
  const keep = useCallback((t: string | null) => useDrafts.getState().put(key, t === null ? null : { text: t, version: version.current ?? '*', asWritten: true }), [key])

  const read = useCallback(async () => {
    try {
      const got = await readText(where, path, 0), mine = useDrafts.getState().drafts[key], kept = mine && !sameText(mine.text, got.text) ? mine : null
      if (mine && !kept) useDrafts.getState().put(key, null)
      version.current = kept?.version ?? got.version
      only.current = whyRead('It', got)
      now.current = kept?.text ?? got.text
      dirty.current = Boolean(kept)
      setText((t) => ({ text: now.current, n: (t?.n ?? 0) + 1 }))
      setState(kept ? 'Not saved' : '')
      setChanged(Boolean(kept && kept.version !== got.version))
      setProblem(null)
    } catch (e) { setProblem((e as Error).message) }
  }, [where, path, key])
  useEffect(() => { setText(null); void read() }, [read])

  const save = useCallback(async (over = false) => {
    window.clearTimeout(rest.current)
    while (flying.current) await flying.current
    if (!dirty.current) return
    if (version.current === null) { setRefused(only.current); return }
    const mine = now.current
    setState('Saving…')
    flying.current = saveText(where, path, mine, over ? '*' : version.current).then((saved) => {
      version.current = saved.version
      dirty.current = now.current !== mine
      keep(dirty.current ? now.current : null)
      setChanged(false)
      setRefused(null)
      setState(dirty.current ? 'Not saved' : '')
    }, (e: Error) => { setState('Not saved'); if (e instanceof CoreProblem && e.code === 'changed') setChanged(true); else setRefused(e.message) }).finally(() => { flying.current = null })
    await flying.current
  }, [where, path, keep])
  const write = useCallback((t: string) => {
    if (t === now.current) return
    now.current = t
    dirty.current = true
    keep(t)
    setState('Not saved')
    window.clearTimeout(rest.current)
    rest.current = window.setTimeout(() => void save(), REST_MS)
  }, [keep, save])
  // Written on disk by something else: read again when nothing waits here; else the core says whether it is the same version.
  useEffect(() => {
    if (!tick || version.current === null) return
    let alive = true
    void Promise.resolve(flying.current).then(async () => {
      if (!alive) return
      if (dirty.current) { void save(); return }
      const had = version.current, got = await readText(where, path, 0).catch(() => null)
      if (!alive || !got || got.version === had || dirty.current || flying.current || version.current !== had) return
      version.current = got.version
      now.current = got.text
      setText((t) => ({ text: got.text, n: (t?.n ?? 0) + 1 }))
    })
    return () => { alive = false }
  }, [tick, where, path, save])
  useEffect(() => {
    const off = writing(() => save())
    // Moved or deleted meanwhile, what is not saved went with it: saved here, it would come back under its old name.
    return () => { off(); if (dirty.current && useDrafts.getState().drafts[key]) void save(); else window.clearTimeout(rest.current) }
  }, [save, key])
  return { text, problem, state, changed, refused, write, save, takeDisk: () => { keep(null); dirty.current = false; void read() }, again: () => { setProblem(null); void read() } }
}
