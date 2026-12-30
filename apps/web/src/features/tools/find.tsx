/* Finding servers (DECISIONS C29): the protocol's own registry on the internet, asked when the person searches. What is said
   of a server there was written by whoever put it there, and is shown as theirs. */
import { useState } from 'react'
import { ChevronRight, ExternalLink, Plus, SearchX } from 'lucide-react'
import { coreGet } from '@/data/core'
import { openOutside } from '@/data/outside'
import { useRead } from '@/data/read'
import { Button, Empty, Icon, Signal, Skeleton } from '@/ui'
import { moment, shortTime } from '@/ui/format'
import { Main } from '@/ui/screen'
import { begin } from './dialogs'
import { hostOf, why, type McpServer } from './kept'
import { Start } from './pages'
import { Inside } from './part'

export interface FoundBlank { name: string; description: string; required: boolean; secret: boolean; value?: string; choices?: string[] }
export interface FoundAddress { url: string; blanks: FoundBlank[]; headers: FoundBlank[] }
export interface FoundServer { name: string; title: string; description: string; version: string; website?: string | null; source?: string | null; addresses: FoundAddress[]; programs: string[]; only_the_old_way: boolean; updated_at?: string | null }
interface Page { servers: FoundServer[]; next?: string | null; read_at: number; problem?: string | null }

const pathOf = (search: string, cursor?: string) => `/tools/registry?search=${encodeURIComponent(search)}${cursor ? `&cursor=${encodeURIComponent(cursor)}` : ''}`

export function FindPage({ servers, onOpen }: { servers: McpServer[]; onOpen: (name: string) => void }) {
  const [typed, setTyped] = useState('')
  // Asked for with a press, not letter by letter: it is somebody else's computer.
  const [asked, setAsked] = useState<string | null>(null)
  return (
    <Main title="Find a server">
      <Inside>
        <Start about="The official registry of MCP servers. Anybody can put one there, so take only what you know, or whose maker you know." />
        <form className="tools__search" role="search" onSubmit={(e) => { e.preventDefault(); if (typed.trim()) setAsked(typed.trim()) }}>
          <input className="d-input" type="search" aria-label="Search the registry" placeholder="A name: github, notion, weather" value={typed} maxLength={100} onChange={(e) => setTyped(e.target.value)} />
          <Button type="submit" variant="primary" disabled={!typed.trim()}>Search</Button>
        </form>
        {asked !== null && <Results key={asked} asked={asked} servers={servers} onOpen={onOpen} />}
      </Inside>
    </Main>
  )
}

function Results({ asked, servers, onOpen }: { asked: string; servers: McpServer[]; onOpen: (name: string) => void }) {
  const { data, error, again } = useRead<Page>(pathOf(asked))
  const [more, setMore] = useState<Page[]>([])
  const [busy, setBusy] = useState(false)
  const [stuck, setStuck] = useState<string | null>(null)
  if (!data) return error ? <Signal level="error" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>{error}</Signal> : <Skeleton rows={5} />
  const all = [data, ...more], next = all.at(-1)!.next
  const found = [...new Map(all.flatMap((p) => p.servers).map((s) => [s.name, s])).values()]
  const problem = all.find((p) => p.problem)?.problem
  const goOn = () => {
    setBusy(true); setStuck(null)
    coreGet<Page>(pathOf(asked, next!)).then((p) => setMore([...more, p]), (e) => setStuck(why(e))).finally(() => setBusy(false))
  }
  if (!found.length) return <Empty icon={SearchX} title={`The registry has nothing named “${asked}”`} text="It searches in names only. A server that is not there can be added by its address." action={<Button onClick={() => begin({ what: 'server' })}>Add one by its address…</Button>} />
  return (
    <>
      {problem && <Signal level="caution">{problem}</Signal>}
      <ul className="tools__found">{found.map((s) => <One key={s.name} server={s} mine={servers.find((m) => m.from === s.name || s.addresses.some((a) => a.url === m.address))} onOpen={onOpen} />)}</ul>
      {stuck && <Signal level="caution">{stuck}</Signal>}
      {next && <div><Button disabled={busy} onClick={goOn}>{busy ? 'Asking…' : 'Show more'}</Button></div>}
      <p className="tools__small">This data comes from the Official MCP Registry, asked {moment(data.read_at, true)}. What is said of each server are its maker’s words.</p>
    </>
  )
}

function One({ server: s, mine, onOpen }: { server: FoundServer; mine?: McpServer; onOpen: (name: string) => void }) {
  const [open, setOpen] = useState(false)
  const add = s.addresses[0]
  const cannot = s.only_the_old_way ? 'It is reached only in the way of 2024, which Demido does not speak.'
    : !add ? s.programs.length ? 'It is a program: install it on this computer yourself, then add the command that starts it.' : 'Its maker does not say where it is.' : null
  return (
    <li className="tools__hit">
      <button type="button" className="tools__hit-what" aria-expanded={open} onClick={() => setOpen(!open)}>
        <Icon icon={ChevronRight} size="sm" />
        <span><strong dir="auto">{s.title}</strong><small className="d-mono">{s.name}</small><span dir="auto" data-whole={open ? '' : undefined}>{s.description || 'It does not say what it is for.'}</span></span>
      </button>
      {mine ? <Button size="sm" onClick={() => onOpen(mine.name)}>Added: open it</Button> : add && <Button size="sm" onClick={() => begin({ what: 'server', found: { server: s, address: add } })}><Icon icon={Plus} size="sm" />Add…</Button>}
      {open && (
        <div className="tools__hit-more">
          {cannot && <p>{cannot}</p>}
          {s.addresses.map((a, i) => <p key={a.url}><span className="d-mono">{a.url}</span>{i > 0 && !mine && <Button size="sm" onClick={() => begin({ what: 'server', found: { server: s, address: a } })}>Add this one…</Button>}</p>)}
          {s.programs.map((p) => <p key={p} className="d-mono">{p}</p>)}
          <p className="tools__ends">
            {s.version && <span className="tools__small">Version {s.version}{s.updated_at && !Number.isNaN(Date.parse(s.updated_at)) ? `, ${shortTime(Date.parse(s.updated_at))}` : ''}</span>}
            {s.website && <Button size="sm" onClick={() => openOutside(s.website!)}><Icon icon={ExternalLink} size="sm" />{hostOf(s.website)}</Button>}
            {s.source && <Button size="sm" onClick={() => openOutside(s.source!)}><Icon icon={ExternalLink} size="sm" />Its source</Button>}
          </p>
        </div>
      )}
    </li>
  )
}
