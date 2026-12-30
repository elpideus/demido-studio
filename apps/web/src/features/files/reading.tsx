/* A Markdown file as it reads: the properties at its very top (YAML between `---` lines, as Obsidian and most site makers write
   them) as a quiet list over the text, never as a heading made of them; its links to other notes as links, and the pictures of
   its own folder where they stand. A picture from anywhere else is not loaded: its address could tell who reads (ui/prose.tsx). */
import { useMemo, useState } from 'react'
import { parse } from 'yaml'
import { fileUrl } from '@/data/session-files'
import { split } from '@/features/vault/properties'
import { Prose } from '@/ui/prose'
import { nameOf, seen } from './kinds'
import { partsOf } from './linked'

const said = (v: unknown): string => (v === null || v === undefined ? '' : Array.isArray(v) ? v.map(said).join(', ') : v instanceof Date ? v.toISOString().slice(0, 10) : typeof v === 'object' ? JSON.stringify(v) : String(v))
/** What stands at the top of a text, a line each; null when it cannot be read as properties. */
export function topOf(front: string): [string, string][] | null {
  try {
    const is = parse(front) as unknown
    return is === null || is === undefined ? [] : typeof is === 'object' && !Array.isArray(is) ? Object.entries(is).map(([k, v]) => [k, said(v)]) : null
  } catch { return null }
}

function Picture({ where, path, name, said, wide }: { where: string; path: string | null; name: string; said: string; wide: number | null }) {
  const [bad, setBad] = useState<string | null>(null)
  if (!path || bad === path) return <p className="files__no-picture">The picture {seen(name)} is not there.</p>
  return <p className="files__in-text"><img src={fileUrl(where, path)} alt={said || nameOf(path)} title={said || undefined} width={wide ?? undefined} loading="lazy" decoding="async" onError={() => setBad(path)} /></p>
}

/** `from`: where the text is, and how a path or a name written in it is found. */
export function Reading({ text, from }: { text: string; from?: { where: string; find: (target: string) => string | null } }) {
  const { front, body } = useMemo(() => split(text), [text])
  const top = useMemo(() => (front === null ? [] : topOf(front)), [front])
  const parts = useMemo(() => (from ? partsOf(top ? body : text) : null), [from, top, body, text])
  const words = parts ? parts.map((p, i) => ('text' in p ? <Prose key={i} text={p.text} /> : <Picture key={i} where={from!.where} path={from!.find(p.picture.target)} name={p.picture.target} said={p.said} wide={p.wide} />)) : <Prose text={top ? body : text} />
  // Not properties after all: two lines drawn across, with a text between them.
  if (!top?.length) return <>{words}</>
  return (
    <>
      <dl className="files__top" aria-label="Its properties">{top.map(([name, value]) => <div key={name}><dt>{name}</dt><dd dir="auto">{value}</dd></div>)}</dl>
      {words}
    </>
  )
}
