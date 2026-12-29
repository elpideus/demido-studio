/* The program behind the Browser: its own copy of Chrome for Testing's headless shell, downloaded from Google when the
   person asks (DECISIONS Z). Shown when it is not here yet, and from the menu. */
import { useEffect, useState, type CSSProperties } from 'react'
import { ArrowLeft, Download, Globe, MessageSquare, RefreshCw, Trash2, X } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent, onMissed } from '@/data/core'
import { toast } from '@/data/toasts'
import { Inside, Part } from '@/features/tools/part'
import { Button, Dialog, Empty, Icon, Signal, Skeleton, Tip } from '@/ui'
import { count, shortSize } from '@/ui/format'
import { Fact, FactList, Fold, Row } from '@/ui/list'
import { Main } from '@/ui/screen'
import { readable } from './words'

interface Kept { version: string; path: string; size: number; checked: string; from: string; kept_at: number }
interface Downloading { version: string; done: number; total: number | null }
interface OpenPage { session: string; address: string; title: string; picture: string | null; idle_ms: number }
interface Status { offered: boolean; kept: Kept | null; downloading: Downloading | null; running: boolean; pages: OpenPage[]; through: number; refused: number }
interface Latest { version: string; url: string; size: number | null }

const NEWS = ['browser.downloaded', 'browser.download.failed', 'browser.removed', 'browser.opened', 'browser.pressed', 'browser.typed', 'browser.started', 'browser.stopped']

/** `onBack`: to the pages, once there is a program to show them. */
export function Program({ onBack, onSession }: { onBack?: () => void; onSession: (id: string) => void }) {
  const [status, setStatus] = useState<Status | null>(null)
  const [latest, setLatest] = useState<Latest | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [progress, setProgress] = useState<Downloading | null>(null)
  const [asked, setAsked] = useState(false)
  const [removing, setRemoving] = useState(false)
  const read = () => coreGet<Status>('/browser').then((s) => { setStatus(s); setError(null) }, (e: Error) => setError(e.message))
  useEffect(() => {
    void read()
    const fresh = () => { setProgress(null); void read() }
    const offs = [onCoreEvent('browser.download', (e) => setProgress(e.data as unknown as Downloading)), ...NEWS.map((k) => onCoreEvent(k, fresh)), onMissed(fresh)]
    const every = setInterval(() => void read(), 15_000)
    return () => { offs.forEach((off) => off()); clearInterval(every) }
  }, [])
  const wanted = Boolean(status?.offered && !status.kept)
  useEffect(() => { if (wanted) coreGet<Latest>('/browser/latest').then(setLatest, () => setLatest(null)) }, [wanted])

  const download = async () => {
    setAsked(true)
    try { const kept = await coreSend<Kept>('POST', '/browser'); toast(`The browser is downloaded: version ${kept.version}, checked by ${kept.checked}.`, undefined, 'task-done') } catch (e) { toast(`Not downloaded. ${(e as Error).message}`, undefined, 'task-failed') }
    setAsked(false)
    setProgress(null)
    void read()
  }
  const stop = () => void coreSend('DELETE', '/browser/download').catch((e: Error) => toast(`Not stopped. ${e.message}`, undefined, 'task-failed'))
  const close = (session: string) => void coreSend('DELETE', `/sessions/${encodeURIComponent(session)}/browser`).then(read, (e: Error) => toast(`Not closed. ${e.message}`, undefined, 'task-failed'))
  const remove = async () => {
    setRemoving(false)
    try { await coreSend('DELETE', '/browser'); toast('The browser is deleted. Your sets of sign-ins are kept.', undefined, 'task-done') } catch (e) { toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed') }
    void read()
  }

  const going = progress ?? status?.downloading ?? null
  const part = going?.total ? Math.min(100, (going.done / going.total) * 100) : 0
  const kept = status?.kept
  return (
    <Main title="The program" lead={onBack && <Tip label="Back to the pages" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Back to the pages" onClick={onBack}><Icon icon={ArrowLeft} /></Button></Tip>}>
      <Inside>
        {error && <Signal level="caution" actions={<Button size="sm" onClick={() => void read()}>Try again</Button>}>The browser could not be read. {error}</Signal>}
        {!status && !error && <Skeleton rows={5} />}
        {status && !status.offered && <Empty icon={Globe} title="No browser for this system" text="It runs on Linux, on macOS, and on 64-bit Windows with an Intel or AMD processor." />}
        {status?.offered && !kept && !going && !asked && (
          <Empty icon={Globe} title="The browser is not here yet" text="Demido opens web pages in a browser of its own, and you can use it too. Nothing is installed on your system, and your other browsers stay as they are."
            action={<Button variant="primary" onClick={() => void download()}><Icon icon={Download} size="sm" />Download{latest?.size ? ` (${shortSize(latest.size)})` : ''}</Button>} />
        )}
        {status?.offered && !kept && (going || asked) && (
          <Part title="Downloading the browser" end={<Button size="sm" onClick={stop}>Stop</Button>}>
            <div className="d-meter" role="meter" aria-label="Downloaded" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(part)}><span style={{ '--d-meter': `${part}%` } as CSSProperties} /></div>
            <p className="br-program__so-far">{going ? `${shortSize(going.done)}${going.total ? ` of ${shortSize(going.total)}` : ''}` : 'Starting…'}</p>
          </Part>
        )}
        {kept && (
          <Part title="Chrome for Testing" end={<Button size="sm" variant="ghost" onClick={() => setRemoving(true)}><Icon icon={Trash2} size="sm" />Delete…</Button>}>
            <FactList>
              <Fact name="Version">{kept.version}</Fact>
              <Fact name="Now">{status.running ? 'Running' : 'It starts with the first page'}</Fact>
              <Fact name="Size">{shortSize(kept.size)}</Fact>
              <Fact name="Requests let through">{count(status.through)}</Fact>
              <Fact name="Requests refused">{count(status.refused)}</Fact>
              <Fact name="Checked by">{kept.checked}</Fact>
              <Fact name="Kept in">{kept.path}</Fact>
            </FactList>
          </Part>
        )}
        {kept && (
          <Part title="Sessions’ pages open now" end={<Tip label="Read again"><Button size="sm" variant="ghost" iconOnly aria-label="Read again" onClick={() => void read()}><Icon icon={RefreshCw} size="sm" /></Button></Tip>}
            note="A session’s tabs close when they are left alone for ten minutes. Yours stay until you close them.">
            {!status.pages.length ? <Empty compact icon={Globe} title="No page is open" text="When Demido opens one in a session, it is here." /> : (
              <div className="d-items">
                {status.pages.map((p) => (
                  <Row key={p.session} title={p.title || readable(p.address) || 'New tab'} sub={readable(p.address)} opens={false} onSelect={() => onSession(p.session)}
                    lead={p.picture ? <img className="br-program__shot" src={`/api/v1/sessions/${encodeURIComponent(p.session)}/browser/pictures/${encodeURIComponent(p.picture)}`} alt="" loading="lazy" /> : <Icon icon={Globe} />}
                    menu={[{ label: 'Its session', lead: <Icon icon={MessageSquare} size="sm" />, onSelect: () => onSession(p.session) }, { label: 'Close its tabs', lead: <Icon icon={X} size="sm" />, onSelect: () => close(p.session) }]} />
                ))}
              </div>
            )}
          </Part>
        )}
        {status?.offered && (
          <div>
            <Fold id="browser.safe" title="What it can reach, and what it asks you">
              <ul className="br-program__says">
                <li>Everything it loads goes through Demido, which lets it reach only the public internet: never this computer or your network.</li>
                <li>Demido opens an address by the same rules as it reads a page. It asks before it presses something only at Cautious, before it types words of its own at Balanced, and before it uses your sign-ins.</li>
                <li>It never types into a password box.</li>
              </ul>
            </Fold>
            <Fold id="browser.from" title="Where it comes from" shut>
              <ul className="br-program__says">
                <li>It is the headless shell of Chrome for Testing, made by Google, downloaded from Google’s storage and used under Google’s terms.</li>
                <li>Google publishes no checksum for it. Demido checks the download against the size and the MD5 that Google’s storage gives with it, which proves that it arrived whole. That it is Google’s rests on the connection to Google’s storage.</li>
              </ul>
            </Fold>
          </div>
        )}
      </Inside>
      {removing && <Dialog open onOpenChange={(o) => !o && setRemoving(false)} title="Delete the browser?" text="Its pages are closed and the program is deleted. Your sets of sign-ins stay, to be used when it is downloaded again. Each is deleted on its own, in Sets of sign-ins."
        actions={<><Button onClick={() => setRemoving(false)}>Cancel</Button><Button variant="danger" onClick={() => void remove()}>Delete</Button></>} />}
    </Main>
  )
}
