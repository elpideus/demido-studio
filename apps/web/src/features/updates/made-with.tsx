/* Made with (DECISIONS R16): the parts of Demido that other people wrote, each with the text of its licence, and Demido's
   own first. A release gathers them (`scripts/notices.mjs`) and puts them beside the window's files. */
import { useDeferredValue, useEffect, useMemo, useState } from 'react'
import { useNavigate } from 'react-router'
import { ExternalLink, SearchX } from 'lucide-react'
import { Empty, Icon, Signal, Skeleton } from '@/ui'
import { Fact, FactList, Find, List, Row, Some } from '@/ui/list'
import { Main, Mid } from '@/ui/screen'

export interface Part { name: string; version: string; licence: string; from: string | null; in: string[]; texts: number[] }
interface Notices { parts: Part[]; texts: string[] }

let kept: Promise<Notices> | null = null
const read = () => (kept ??= fetch('./notices.json').then((r) => (r.ok && r.headers.get('content-type')?.includes('json') ? (r.json() as Promise<Notices>) : Promise.reject(new Error('none')))).catch((e) => { kept = null; throw e }))
/** For a test: the next look reads them again. */
export const forget = () => { kept = null }

/** A licence's text for a window of any width: its lines were broken for a page of 72 letters. A line that was full goes on
    with the next, unless that one begins something: an item, a heading, another's copyright. */
export function flowing(text: string): string {
  const out: string[] = []
  let full = false
  for (const line of text.split('\n')) {
    const t = line.trim()
    const begins = !t || /^([-*•·>#=+|]|\d+(\.\d+)*[.):]|\(?[a-z0-9]{1,3}[.)]\s|copyright\b|\(c\)|©|https?:)/i.test(t) || /^[A-Z][A-Z0-9 ,.&/-]{6,40}$/.test(t)
    if (full && !begins) out[out.length - 1] += ` ${t}`
    else out.push(t)
    full = t.length >= 45
  }
  return out.join('\n')
}

const keyOf = (p: Part) => `${p.name} ${p.version}`
/** The part an address names: "/updates/made-with/react%2019.3.1". */
const addressOf = (p: Part) => `/updates/made-with/${encodeURIComponent(keyOf(p))}`

export function MadeWith({ part }: { part: string }) {
  const go = useNavigate()
  const [all, setAll] = useState<Notices | null>(null)
  const [none, setNone] = useState(false)
  const [q, setQ] = useState('')
  const wanted = useDeferredValue(q).trim().toLowerCase()
  useEffect(() => { let here = true; read().then((n) => here && setAll(n), () => here && setNone(true)); return () => { here = false } }, [])
  const found = useMemo(() => {
    const words = wanted.split(/\s+/).filter(Boolean)
    return all?.parts.filter((p) => { const said = `${p.name} ${p.version} ${p.licence} ${p.in.join(' ')}`.toLowerCase(); return words.every((w) => said.includes(w)) }) ?? []
  }, [all, wanted])
  const now = all?.parts.find((p) => keyOf(p) === part) ?? all?.parts[0]
  const shown = useMemo(() => now?.texts.map((t) => flowing(all!.texts[t]!)), [now]) // eslint-disable-line react-hooks/exhaustive-deps
  if (none) return <Main title="Made with"><div className="app-page"><div className="app-page__inner app-page__inner--narrow"><Signal level="note">A release of Demido carries the licences of the parts it is made with, here. This one was built without them: <code>node scripts/notices.mjs</code> gathers them.</Signal></div></div></Main>
  return (
    <>
      <Mid label="Parts" find={<Find value={q} onChange={setQ} label="Search the parts" placeholder="A name or a licence" />}>
        {!all ? <Skeleton rows={8} /> : !found.length ? <Empty compact icon={SearchX} title="No part like that" text="Search for its name, or for a licence such as MIT." /> : (
          <List label="Parts">
            <Some of={found} open={(p) => p === now}>
              {(p) => <Row key={keyOf(p)} title={p.name} sub={p.licence} end={/^\d/.test(p.version) ? p.version : undefined} current={p === now} onSelect={() => go(addressOf(p))} />}
            </Some>
          </List>
        )}
      </Mid>
      <Main title={now?.name ?? 'Made with'} sub={now && (/^\d/.test(now.version) ? <span className="d-mono">{now.version}</span> : now.version)}
        actions={now?.from && /^https?:/.test(now.from) ? <a className="d-button d-button--sm d-button--ghost" href={now.from} target="_blank" rel="noopener noreferrer"><Icon icon={ExternalLink} size="sm" />Its page</a> : undefined}>
        {!all || !now ? <Skeleton rows={6} /> : (
          <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
            {now === all.parts[0] && <p className="upd-note">Demido Studio is free software: anyone may use it, change it and pass it on under this licence. It is made with {(all.parts.length - 1).toLocaleString('en')} parts that other people wrote, each under its own.</p>}
            <FactList>
              <Fact name="Licence">{now.licence}</Fact>
              {now.in.length > 0 && <Fact name="Used in">{said(now.in)}</Fact>}
            </FactList>
            {shown?.map((text, i) => <div key={now.texts[i]} className="upd-licence">{text}</div>)}
          </div></div>
        )}
      </Main>
    </>
  )
}
const said = (of: string[]) => { const s = of.length > 1 ? `${of.slice(0, -1).join(', ')} and ${of.at(-1)}` : of[0]!; return s[0]!.toUpperCase() + s.slice(1) }
