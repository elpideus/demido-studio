/* What can be done with the page in front as a whole (DECISIONS Z32): on paper, as a file, what its site keeps here, and what
   it did. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Cookie, Database, History, LockOpen, Lock, MapPinOff, RotateCw, ShieldCheck } from 'lucide-react'
import { clearSite, hearConsole, nameOf, paperUrl, readLog, readSite, takePage, useBrowser, type PageLog, type PageRequest, type Site } from '@/data/browser'
import { openOutside } from '@/data/outside'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Segmented, Skeleton } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { count, plural, shortSize } from '@/ui/format'
import type { Live } from './live'
import { readable } from './words'

/** North America writes on Letter, the rest of the world on A4. */
const onLetter = () => /-(US|CA|MX|PH|CL|CO|VE)\b/i.test(navigator.language)
const wrong = (what: string) => (e: Error) => { toast(`${what} ${e.message.charAt(0).toUpperCase()}${e.message.slice(1)}${/[.!?]$/.test(e.message) ? '' : '.'}`, undefined, 'task-failed') }

/** Saves the page in front as a PDF, or as a picture of all of it. `toPrint`: because this window cannot print it. */
export async function savePage(owner: string, as: 'pdf' | 'picture', toPrint = false) {
  try {
    const { name, file, cut } = await takePage(owner, as, onLetter())
    const at = URL.createObjectURL(file), a = document.createElement('a')
    a.href = at
    a.download = name
    a.click()
    setTimeout(() => URL.revokeObjectURL(at), 60_000)
    toast(toPrint ? `This window cannot print by itself. Saved to print from there: ${name}` : cut ? 'Saved. The page is longer than a picture can be: it ends where the picture does.' : `Saved: ${name}`, undefined, 'task-done')
  } catch (e) { wrong('Not saved.')(e as Error) }
}

/** Prints the page in front, as the site means it to be printed: its PDF, with this browser's own print window. */
export function printPage(owner: string, page: Document) {
  if (!navigator.pdfViewerEnabled) return void savePage(owner, 'pdf', true)
  page.getElementById('br-paper')?.remove()
  const paper = page.createElement('iframe')
  paper.id = 'br-paper'
  paper.className = 'br-paper'
  paper.title = 'The page, to be printed'
  paper.onload = () => {
    try { paper.contentWindow!.focus(); paper.contentWindow!.print() } catch { void savePage(owner, 'pdf', true) }
  }
  paper.src = paperUrl(owner, onLetter())
  page.body.append(paper)
}

/** What the site in front is, and what it keeps in these sign-ins. */
export function SiteDialog({ live, profile, onClose }: { live: Live; profile: string | null; onClose: () => void }) {
  const profiles = useBrowser((s) => s.profiles)
  const [site, setSite] = useState<Site | null>(null)
  const [why, setWhy] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  useEffect(() => { void readSite(live.owner).then(setSite, (e: Error) => setWhy(e.message)) }, [live.owner])
  const clear = async () => {
    setBusy(true)
    try { const now = await clearSite(live.owner); setSite(now); toast(`${now.site} keeps nothing here any more.`, undefined, 'task-done') } catch (e) { wrong('Not cleared.')(e as Error) }
    setBusy(false)
  }
  const within = profile === 'private' ? 'Private' : nameOf(profiles, profile ?? 'mine')
  const keeps = site && (site.cookies > 0 || site.stored > 0)
  const line = (icon: typeof Cookie, children: ReactNode) => <li><Icon icon={icon} size="sm" /><span>{children}</span></li>
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={site?.site ?? 'This site'} actions={<>
      {keeps && <Button variant="danger" disabled={busy} onClick={() => void clear()}>{busy ? 'Clearing…' : 'Clear what it keeps'}</Button>}
      <Button onClick={onClose}>Close</Button></>}>
      {why ? <p>{why.charAt(0).toUpperCase()}{why.slice(1)}.</p> : !site ? <Skeleton rows={4} /> : (
        <ul className="br-site">
          {site.private ? line(Lock, 'The connection is private: nobody on the way can read or change what you send.') : line(LockOpen, 'The connection is not private: others on the way can read and change what you send.')}
          {line(Cookie, site.cookies ? <>It has {plural(site.cookies, 'cookie')} in {within}. If you are signed in there, that is among them.</> : <>It has no cookies in {within}.</>)}
          {line(Database, site.stored ? `It stored ${shortSize(site.stored)} besides.` : 'It stored nothing besides.')}
          {live.own && profile !== 'private' && line(History, site.visited ? `You were on ${site.visited === 1 ? 'one of its pages' : `${count(site.visited)} of its pages`} in the last year.` : 'You were on none of its pages before.')}
          {line(MapPinOff, <>No site here is given your place, your camera, your microphone, or notices to send. One that needs them works <button type="button" className="br-link" onClick={() => openOutside(live.tab!.address)}>in your own browser</button>.</>)}
          {keeps && line(ShieldCheck, 'Clearing it signs you out there, and every session that uses these sign-ins with you.')}
        </ul>
      )}
    </Dialog>
  )
}

const FAILED = (r: PageRequest) => r.failed !== null || (r.status ?? 0) >= 400
/** What the page did: what it asked for, and what went wrong with it. */
export function LogDialog({ live, onClose }: { live: Live; onClose: () => void }) {
  const [log, setLog] = useState<PageLog | null>(null)
  const [shown, setShown] = useState<'requests' | 'lines'>('requests')
  const [only, setOnly] = useState(false)
  const end = useRef<HTMLDivElement>(null)
  const read = () => void readLog(live.owner).then(setLog, (e: Error) => { wrong('Not read.')(e); onClose() })
  useEffect(read, [live.owner])
  useEffect(() => { end.current?.scrollIntoView?.({ block: 'end' }) }, [log, shown])
  const hear = () => void hearConsole(live.owner).then((l) => { setLog(l); setShown('lines') }, wrong('Its console is not heard.'))
  const requests = (log?.requests ?? []).filter((r) => !only || FAILED(r))
  const text = () => [...(log?.requests ?? []).map((r) => `${r.method} ${r.address} ${r.failed ?? r.status ?? '…'} ${r.kind} ${r.size}`), '', ...(log?.lines ?? [])].join('\n')
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="What the page did" text="The newest is last. Pages can tell when their console is heard, so it is only once you ask."
      actions={<>
        {log && !log.console && <Button onClick={hear}>Hear its console</Button>}
        <Button disabled={!log} onClick={() => void copyText(text())}>Copy</Button>
        <Button onClick={read}><Icon icon={RotateCw} size="sm" />Read again</Button>
        <Button variant="primary" onClick={onClose}>Close</Button></>}>
      <div className="br-log__head">
        <Segmented label="What is shown" value={shown} onChange={setShown} options={[{ value: 'requests', label: `Requests${log ? ` (${count(log.requests.length)})` : ''}` }, { value: 'lines', label: `Said${log ? ` (${count(log.lines.length)})` : ''}` }]} />
        {shown === 'requests' && <label className="d-check"><input type="checkbox" className="d-checkbox" checked={only} onChange={(e) => setOnly(e.target.checked)} />Only what failed</label>}
      </div>
      <div className="br-log" tabIndex={0} role="region" aria-label={shown === 'requests' ? 'Requests' : 'What was said'}>
        {!log ? <Skeleton rows={6} />
          : shown === 'lines' ? (log.lines.length ? log.lines.map((l, i) => <p key={i} dir="auto">{l}</p>) : <p className="br-log__none">{log.console ? 'Nothing was said yet.' : 'The browser has nothing to say of it. Its console is not heard.'}</p>)
          : requests.length ? requests.map((r, i) => (
            <p key={i} data-failed={FAILED(r) ? '' : undefined} title={r.address}><b>{r.failed ? 'Failed' : r.status ?? '…'}</b><span>{r.method === 'GET' ? '' : `${r.method} `}{readable(r.address) || r.address}</span><small>{r.failed ?? [r.kind, r.size > 0 && shortSize(r.size)].filter(Boolean).join(', ')}</small></p>
          )) : <p className="br-log__none">{only ? 'Nothing failed.' : 'It asked for nothing yet.'}</p>}
        <div ref={end} />
      </div>
    </Dialog>
  )
}
