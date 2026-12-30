/* What one session's model may use (DECISIONS C27): every tool, server and skill that is on in Tools, each switched for this
   session alone. In the session's details as a line, and all of them in a dialog. */
import { useState } from 'react'
import { useNavigate } from 'react-router'
import { SlidersHorizontal } from 'lucide-react'
import { Button, Dialog, Icon, SettingRow, Signal, Skeleton, Switch } from '@/ui'
import { plural } from '@/ui/format'
import { Find, Some } from '@/ui/list'
import { BUILT_IN } from './built-in'
import { called, serverCalled, switchOff, titled, useKept, useOff } from './kept'
import './tools.css'

/** One switch: what it turns (`tool:read_file`, several for a group of Demido's own), and what it belongs to. */
interface One { what: string[]; label: string; does: string; words: string; /** Off with this, when that is off. */ of?: string }

function useAll(): { title: string; things: One[] }[] | null {
  const { installed, servers, skills } = useKept()
  if (!installed.data || !servers.data || !skills.data) return installed.error || servers.error || skills.error ? [] : null
  return [
    { title: 'Built in', things: BUILT_IN.map((g) => ({ what: g.tools.filter((t) => t.name !== 'plan').map((t) => `tool:${t.name}`), label: g.name, does: g.about, words: `${g.words} ${g.tools.map((t) => t.label).join(' ')}` })) },
    { title: 'Installed', things: installed.data.map((t) => ({ what: [`tool:${t.manifest.name}`], label: called(t.manifest.name), does: t.manifest.about, words: t.manifest.publisher })) },
    ...servers.data.map((s) => ({ title: serverCalled(s), things: [
      { what: [`server:${s.name}`], label: `All of ${serverCalled(s)}`, does: `${plural(s.tools.length, 'tool')}, and what else it has.`, words: `server mcp ${s.name}` },
      ...s.tools.map((t) => ({ what: [`tool:${t.offered_as}`], label: titled(t), does: t.description, words: `${t.name} ${s.name}`, of: `server:${s.name}` })),
    ] })),
    { title: 'Skills', things: skills.data.map((s) => ({ what: [`skill:${s.name}`], label: s.name, does: s.description, words: 'skill' })) },
  ].filter((g) => g.things.length)
}

export function SessionTools({ session }: { session: string }) {
  const [open, setOpen] = useState(false)
  const { session: here } = useOff(session)
  return (
    <>
      <p className="sess-note">{here.length ? `${plural(here.length, 'tool')} ${here.length === 1 ? 'is' : 'are'} off in this session.` : 'Everything that is on in Tools.'}</p>
      <div><Button size="sm" onClick={() => setOpen(true)}><Icon icon={SlidersHorizontal} size="sm" />Choose…</Button></div>
      {open && <Choose session={session} onClose={() => setOpen(false)} />}
    </>
  )
}

function Choose({ session, onClose }: { session: string; onClose: () => void }) {
  const all = useAll()
  const { everywhere, session: here } = useOff(session)
  const [q, setQ] = useState('')
  const navigate = useNavigate()
  const needle = q.trim().toLocaleLowerCase()
  const groups = all?.map((g) => ({ ...g, things: g.things.filter((t) => !needle || `${g.title} ${t.label} ${t.does} ${t.words}`.toLocaleLowerCase().includes(needle)) })).filter((g) => g.things.length)
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Tools in this session" text="Only for this session. What is off is not told to its model, from its next answer on."
      actions={<>{here.length > 0 && <Button variant="ghost" onClick={() => void switchOff(here, false, session)}>Turn all on again</Button>}<Button onClick={() => { onClose(); navigate('/tools') }}>Open Tools</Button><Button variant="primary" onClick={onClose}>Done</Button></>}>
      <Find main={false} value={q} onChange={setQ} label="Search the tools" />
      <div className="tools__choose">
        {!groups ? <Skeleton rows={5} /> : !groups.length ? (needle ? <p className="tools__small">Nothing answers to “{q.trim()}”.</p> : <Signal level="error">The tools could not be read.</Signal>) : groups.map((g) => (
          <section key={g.title} aria-label={g.title}>
            <h3>{g.title}</h3>
            <div className="d-settings">
              <Some key={needle} of={g.things} first={20}>{(t) => {
                const never = t.what.every((w) => everywhere.includes(w)) || (t.of !== undefined && everywhere.includes(t.of))
                const whole = t.of !== undefined && here.includes(t.of)
                const off = t.what.every((w) => here.includes(w) || everywhere.includes(w))
                return <SettingRow key={t.what[0]} label={t.label} desc={never ? 'Off in Tools, for every session.' : <span className="tools__brief" dir="auto">{t.does}</span>}><Switch label={`${t.label} in this session`} checked={!never && !whole && !off} disabled={never || whole} onChange={(on) => void switchOff(t.what, !on, session)} /></SettingRow>
              }}</Some>
            </div>
          </section>
        ))}
      </div>
    </Dialog>
  )
}
