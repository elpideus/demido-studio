/* A Markdown file as it reads: the properties at its very top (YAML between `---` lines, as Obsidian and most site makers write
   them) as a quiet list over the text, never as a heading made of them. */
import { useMemo } from 'react'
import { parse } from 'yaml'
import { split } from '@/features/vault/properties'
import { Prose } from '@/ui/prose'

const said = (v: unknown): string => (v === null || v === undefined ? '' : Array.isArray(v) ? v.map(said).join(', ') : v instanceof Date ? v.toISOString().slice(0, 10) : typeof v === 'object' ? JSON.stringify(v) : String(v))
/** What stands at the top of a text, a line each; null when it cannot be read as properties. */
export function topOf(front: string): [string, string][] | null {
  try {
    const is = parse(front) as unknown
    return is === null || is === undefined ? [] : typeof is === 'object' && !Array.isArray(is) ? Object.entries(is).map(([k, v]) => [k, said(v)]) : null
  } catch { return null }
}

export function Reading({ text }: { text: string }) {
  const { front, body } = useMemo(() => split(text), [text])
  const top = useMemo(() => (front === null ? [] : topOf(front)), [front])
  // Not properties after all: two lines drawn across, with a text between them.
  if (!top) return <Prose text={text} />
  return (
    <>
      {top.length > 0 && <dl className="files__top" aria-label="Its properties">{top.map(([name, value]) => <div key={name}><dt>{name}</dt><dd dir="auto">{value}</dd></div>)}</dl>}
      <Prose text={body} />
    </>
  )
}
