/* The servers a session's model started (brief 4.26, DECISIONS T32 to T35): above the message box while one runs,
   each with its address, to open in Demido's browser (where the model sees it too) or in a tab of the person's own
   when the window is on the same computer, what it printed, and a way to stop it. */
import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { Globe, ScrollText, Server, Square } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { toast } from '@/data/store'
import { Button, Dialog, Icon, Tip } from '@/ui'

export interface ServerPort { inside: number; address: string }
export interface ServerShown { n: number; session: string; command: string; started: number; ports: ServerPort[]; ended: string | null; last_used: number }

const base = (id: string) => `/sessions/${encodeURIComponent(id)}/servers`
/** Whether this window runs on the computer the servers run on: only then is their address one it can open. */
const here = () => ['127.0.0.1', 'localhost', '[::1]'].includes(location.hostname)

export function useServers(id: string): ServerShown[] {
  const [all, setAll] = useState<ServerShown[]>([])
  useEffect(() => {
    let live = true
    const read = () => void coreGet<ServerShown[]>(base(id)).then((got) => live && setAll(got), () => live && setAll([]))
    read()
    const off = ['server.started', 'server.port', 'server.ended'].map((kind) => onCoreEvent(kind, (e) => { if (e.subject === id) read() }))
    return () => { live = false; off.forEach((o) => o()) }
  }, [id])
  return all
}

function Log({ id, server, onClose }: { id: string; server: ServerShown; onClose: () => void }) {
  const [text, setText] = useState<string | null>(null)
  useEffect(() => {
    let live = true
    const read = () => void fetch(`/api/v1${base(id)}/${server.n}/output`).then((r) => r.text()).then((t) => live && setText(t), () => live && setText(''))
    read()
    const every = setInterval(read, 2000)
    return () => { live = false; clearInterval(every) }
  }, [id, server.n])
  return (
    <Dialog wide open onOpenChange={(o) => !o && onClose()} title={`What server ${server.n} printed`} text={server.command} actions={<Button onClick={onClose}>Close</Button>}>
      <pre className="chat__server-log" aria-live="polite">{text === null ? 'Reading…' : text.trim() || 'It printed nothing yet.'}</pre>
    </Dialog>
  )
}

export function ServersBar({ id }: { id: string }) {
  const navigate = useNavigate()
  const running = useServers(id).filter((s) => !s.ended)
  const [log, setLog] = useState<ServerShown | null>(null)
  if (running.length === 0) return null
  const inDemido = async (address: string) => {
    try {
      await coreSend('POST', `/browser/places/${encodeURIComponent(id)}/tabs`, { address })
      navigate(`/browser?place=${encodeURIComponent(id)}`)
    } catch (e) { toast(`Not opened. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const stop = (s: ServerShown) => void coreSend<boolean>('DELETE', `${base(id)}/${s.n}`).then(() => toast(`Server ${s.n} is stopped.`), (e) => toast(`Not stopped. ${(e as Error).message}`, undefined, 'task-failed'))
  return (
    <>
    <ul className="chat__queued" aria-label="Servers the model started">
      {running.map((s) => (
        <li key={s.n} className="chat__queued-item chat__server">
          <Icon icon={Server} size="sm" />
          <span className="chat__queued-text" title={s.command}>Server {s.n} · <code>{s.command}</code></span>
          {s.ports.length === 0 && <span className="chat__queued-when">Starting…</span>}
          {s.ports.map((p) => (
            <span key={p.inside} className="chat__server-port">
              {here()
                ? <Tip label={`Open it in a tab of your own (port ${p.inside} inside)`}><a className="chat__server-address" href={p.address} target="_blank" rel="noreferrer">{p.address.replace(/^http:\/\//, '').replace(/\/$/, '')}</a></Tip>
                : <span className="chat__queued-when" title={`Port ${p.inside} inside`}>{p.address.replace(/^http:\/\//, '').replace(/\/$/, '')}</span>}
              <Tip label="Open it in Demido's browser, in this session's tabs"><Button size="sm" variant="ghost" iconOnly aria-label={`Open server ${s.n} in Demido's browser`} onClick={() => void inDemido(p.address)}><Icon icon={Globe} size="sm" /></Button></Tip>
            </span>
          ))}
          <Tip label="What it printed"><Button size="sm" variant="ghost" iconOnly aria-label={`What server ${s.n} printed`} onClick={() => setLog(s)}><Icon icon={ScrollText} size="sm" /></Button></Tip>
          <Tip label="Stop it"><Button size="sm" variant="ghost" iconOnly aria-label={`Stop server ${s.n}`} onClick={() => stop(s)}><Icon icon={Square} size="sm" /></Button></Tip>
        </li>
      ))}
    </ul>
    {log && <Log id={id} server={log} onClose={() => setLog(null)} />}
    </>
  )
}
