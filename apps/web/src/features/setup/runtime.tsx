/* The model runtime: what is installed on this computer, what its publisher offers, and installing it.
   Everything here goes through the core (core/crates/demido-core/src/runtime). */
import { useCallback, useEffect, useRef, useState } from 'react'
import { coreGet, coreSend, onCoreEvent, onMissed } from '@/data/core'
import type { CoreAvailable, CoreInstalled, CoreOffer, CoreProgress, CoreRuntimeStatus } from '@/data/core'
import { toast } from '@/data/toasts'
import './setup.css'
import { Cpu, Download, PackageCheck, Trash2 } from 'lucide-react'
import { Button, Dialog, Icon, Section, SettingRow, Signal, Skeleton, Switch } from '@/ui'

const MB = 1024 * 1024
const mb = (bytes: number) => (bytes < MB ? 'under 1 MB' : bytes < 10 * MB ? `${(bytes / MB).toFixed(1)} MB` : `${Math.round(bytes / MB)} MB`)

/** How long ago, in words: "just now", "12 minutes ago", "3 hours ago". */
function ago(at: number): string {
  const minutes = Math.max(0, Math.round((Date.now() - at) / 60_000))
  if (minutes < 1) return 'just now'
  if (minutes < 60) return `${minutes} minute${minutes === 1 ? '' : 's'} ago`
  const hours = Math.round(minutes / 60)
  return hours < 48 ? `${hours} hour${hours === 1 ? '' : 's'} ago` : `${Math.round(hours / 24)} days ago`
}

function words(p: CoreProgress): string {
  switch (p.step) {
    case 'downloading': return p.total > 0 ? `Downloading ${p.file ?? ''} · ${mb(p.done)} of ${mb(p.total)}` : `Downloading ${p.file ?? ''} · ${mb(p.done)}`
    case 'unpacking': return 'Unpacking'
    case 'trying': return 'Trying that it starts'
    default: return 'Asking the publisher what it offers'
  }
}

function InstalledRow({ r, onGone }: { r: CoreInstalled; onGone: () => void }) {
  const [sure, setSure] = useState(false)
  const [busy, setBusy] = useState(false)
  const remove = async () => {
    setBusy(true)
    try {
      await coreSend('DELETE', `/runtime/installed/${encodeURIComponent(r.id)}`)
      toast(`Removed ${r.name}. ${mb(r.size)} freed.`, undefined, 'task-done')
      onGone()
    } catch (e) {
      toast(`Not removed. ${(e as Error).message}`, undefined, 'task-failed')
    }
    setBusy(false)
    setSure(false)
  }
  /** Asks the installed program again whether it starts and what it sees. Nothing is downloaded. */
  const tryAgain = async () => {
    setBusy(true)
    try {
      const now = await coreSend<CoreInstalled>('POST', `/runtime/installed/${encodeURIComponent(r.id)}/check`)
      toast(now.problem ? `It still does not start. ${now.problem}` : now.caution ?? 'It starts.', undefined, now.problem ? 'task-failed' : 'task-done')
      onGone()
    } catch (e) {
      toast(`Not tried. ${(e as Error).message}`, undefined, 'task-failed')
    }
    setBusy(false)
  }
  return (
    <>
      <SettingRow icon={PackageCheck} label={r.name} desc={r.version ? `Build ${r.build} · ${mb(r.size)} on the disk` : 'It does not start.'}
        details={<>
          <p>{r.checked ? 'Every file matched the checksum its publisher lists.' : 'Its publisher listed no checksum, so the download was not checked.'}</p>
          {r.version && <p>It says of itself: <span className="rt__says">{r.version}</span></p>}
          {r.devices.map((d) => <p key={d}>It sees: <span className="rt__says">{d}</span></p>)}
        </>}>
        <Button size="sm" variant="ghost" disabled={busy} onClick={() => void tryAgain()}>{busy && !sure ? 'Trying…' : 'Try it'}</Button>
        <Button size="sm" variant="ghost" iconOnly aria-label={`Remove ${r.name}…`} onClick={() => setSure(true)}><Icon icon={Trash2} size="sm" /></Button>
      </SettingRow>
      {(r.problem || r.caution) && <div className="rt__meter"><Signal level="caution">{r.problem ? <span className="rt__says">{r.problem}</span> : r.caution}</Signal></div>}
      {sure && (
        <Dialog open onOpenChange={(o) => !o && setSure(false)} title={`Remove ${r.name}?`} text={`${mb(r.size)} of the disk is free again. Models stay, and need a runtime to answer; it can be downloaded again.`}
          actions={<><Button onClick={() => setSure(false)}>Keep it</Button><Button variant="danger" disabled={busy} onClick={() => void remove()}>Remove {mb(r.size)}</Button></>} />
      )}
    </>
  )
}

function OfferRow({ o, installed, busy, onInstall }: { o: CoreOffer; installed: boolean; busy: boolean; onInstall: (extra: boolean) => void }) {
  const [extra, setExtra] = useState(o.needs_extra)
  const total = o.size + (extra ? o.extra_size : 0)
  return (
    <SettingRow icon={Cpu} label={o.name} desc={<>{o.recommended ? 'Suits this computer best. ' : ''}{o.why}
      {o.extra.length > 0 && <span className="rt__extra"><Switch label={`With NVIDIA’s libraries, ${mb(o.extra_size)}`} checked={extra} onChange={setExtra} /><span>With NVIDIA’s libraries, {mb(o.extra_size)}: {o.needs_extra ? 'this system seems not to have them.' : 'this system seems to have them already.'}</span></span>}</>}
      details={<p>The file is <span className="rt__says">{o.file.name}</span>, {mb(o.size)}. It is checked against the checksum its publisher lists, and a download that stops goes on from where it stopped.</p>}>
      <Button size="sm" variant={o.recommended && !installed ? 'primary' : 'ghost'} disabled={busy} onClick={() => onInstall(extra)}>{!installed && <Icon icon={Download} size="sm" />}{installed ? 'Install again' : `Download · ${mb(total)}`}</Button>
    </SettingRow>
  )
}

/** `onStatus`: told what is installed each time it is read, by whoever shows whether there is one that starts. */
export function Runtime({ onStatus }: { onStatus?: (now: CoreRuntimeStatus) => void }) {
  const [status, setStatus] = useState<CoreRuntimeStatus | null>(null)
  const [offered, setOffered] = useState<CoreAvailable | null>(null)
  const [asking, setAsking] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  /** Progress as the core tells it, several times a second. Newer than `status.installing`. */
  const [told, setTold] = useState<CoreProgress | null>(null)

  const onRead = useRef(onStatus)
  onRead.current = onStatus

  const read = useCallback(async () => {
    try {
      const now = await coreGet<CoreRuntimeStatus>('/runtime')
      setStatus(now)
      onRead.current?.(now)
    } catch (e) {
      setProblem((e as Error).message)
    }
  }, [])

  useEffect(() => {
    void read()
    const ended = (say?: (message: string) => void) => (e: { data: Record<string, unknown> }) => {
      setTold(null)
      void read()
      say?.(String(e.data.message ?? ''))
    }
    const stops = [
      onCoreEvent('runtime.install.progress', (e) => setTold(e.data as unknown as CoreProgress)),
      onCoreEvent('runtime.installed', ended(() => toast('The runtime is installed.', undefined, 'task-done'))),
      onCoreEvent('runtime.install.failed', ended((message) => setProblem(message))),
      onCoreEvent('runtime.install.stopped', ended((message) => toast(message))),
      onCoreEvent('runtime.removed', ended()),
      onMissed(() => { setTold(null); void read() }),
    ]
    return () => stops.forEach((stop) => stop())
  }, [read])

  const ask = async (fresh: boolean) => {
    setAsking(true)
    setProblem(null)
    try {
      setOffered(await coreGet<CoreAvailable>(`/runtime/available?fresh=${fresh}`))
    } catch (e) {
      setProblem((e as Error).message)
    }
    setAsking(false)
  }
  const install = async (o: CoreOffer, extra: boolean) => {
    setProblem(null)
    try {
      setTold(await coreSend<CoreProgress>('POST', '/runtime/install', { backend: o.id, extra }))
    } catch (e) {
      setProblem((e as Error).message)
    }
  }
  const stop = async () => {
    try {
      await coreSend('DELETE', '/runtime/install')
    } catch (e) {
      setProblem((e as Error).message)
    }
  }

  if (!status) return problem ? <Signal level="caution" actions={<Button size="sm" onClick={() => { setProblem(null); void read() }}>Try again</Button>}>What is installed could not be read. {problem}</Signal> : <Skeleton rows={2} lead />
  const installing = told ?? status.installing
  const percent = installing && installing.total > 0 ? Math.min(100, Math.round((installing.done / installing.total) * 100)) : null
  return (
    <div className="rt">
      {problem && <Signal level="caution" actions={<Button size="sm" variant="ghost" onClick={() => setProblem(null)}>Dismiss</Button>}>{problem}</Signal>}
      <Section title="Installed" about={<p>Demido starts the runtime with a model when one is needed, and unloads a model that was not used for a while. It is downloaded from the people who make it, and kept in <span className="rt__says">{status.folder}</span>.</p>}>
        <div className="d-settings">
          {status.installed.map((r) => <InstalledRow key={r.id} r={r} onGone={read} />)}
          {status.installed.length === 0 && !installing && <SettingRow icon={Cpu} label="None yet" desc="Models on this computer cannot run without one." />}
          {installing && (
            <>
              <SettingRow icon={Download} label={installing.name} desc={`${words(installing)}${percent !== null && installing.step === 'downloading' ? ` · ${percent}%` : ''}`}><Button size="sm" variant="ghost" onClick={() => void stop()}>Stop</Button></SettingRow>
              <div className="rt__meter"><div className="d-meter" role="meter" aria-valuenow={percent ?? 0} aria-valuemin={0} aria-valuemax={100} aria-label={`Installing ${installing.name}`} data-indeterminate={percent === null ? '' : undefined}><span style={{ '--d-meter': `${percent ?? 0}%` } as React.CSSProperties} /></div></div>
            </>
          )}
        </div>
      </Section>
      <Section title={offered ? `${offered.runtime}, build ${offered.build}` : 'What there is for this computer'}
        about={offered ? <p>As its publisher offers it for this computer. {offered.stale ? '' : `Asked ${ago(offered.asked_at)}; the answer is kept for an hour, so looking again costs nothing.`}</p> : undefined}
        action={offered ? <Button size="sm" variant="ghost" disabled={asking} onClick={() => void ask(true)}>{asking ? 'Asking…' : 'Ask again'}</Button> : undefined}>
        {!offered ? (
          <div className="d-settings"><SettingRow icon={Download} label={`The newest build of ${status.runtime}`} desc="Asks github.com. Nothing is downloaded until you choose.">
            <Button size="sm" variant={status.installed.length === 0 && !installing ? 'primary' : undefined} disabled={asking} onClick={() => void ask(false)}>{asking ? 'Asking…' : 'See what is offered'}</Button>
          </SettingRow></div>
        ) : offered.offers.length > 0 ? (
          <div className="d-settings">{offered.offers.map((o) => <OfferRow key={o.id} o={o} busy={Boolean(installing)} installed={status.installed.some((r) => r.build === offered.build && r.backend === o.id)} onInstall={(extra) => void install(o, extra)} />)}</div>
        ) : <p className="set-what">Nothing in this build suits this computer.</p>}
        {offered?.stale && <Signal level="note">GitHub could not be asked just now, so this is what it offered {ago(offered.asked_at)}. {offered.stale}</Signal>}
      </Section>
    </div>
  )
}
