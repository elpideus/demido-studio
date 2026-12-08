/* Your own Demido (DECISIONS I17 to I20; research note 48, wave G): the person's own copy of the window's source,
   which they change, or ask a model to change, in a session whose folder it is. Demido builds it in its sandbox and shows
   what changed and how it reads; only the person uses a build. Every version stays, and any can be gone back to; Demido's
   own window is always at /demido/, and `demido own-window off` brings it back from a terminal. When Demido moves on,
   the person's changes are carried onto it, and what both sides changed differently is left for them to settle. */
import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { ArrowRightLeft, Check, Copy, ExternalLink, FileMinus, FilePen, FilePlus, Hammer, History, MessageSquare, Play, ShieldCheck, Trash2, Undo2 } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { useCore } from '@/data/core'
import { modelForApps } from '@/data/apps'
import { buildOwn, carryOwn, makeOwn, ownOff, ownVersion, readOwn, reviewOwn, throwAwayOwn, useOwn, takeOwnBuild, watchOwn, type OwnStatus } from '@/data/own'
import { changeSession, newSession } from '@/data/real-sessions'
import { toast } from '@/data/store'
import { AuditShown } from '@/desktop/audit'
import { useInsert } from '@/features/sessions/draft'
import { firstModel } from '@/features/sessions/real'
import { Button, Dialog, Empty, Glyph, Icon, Page, Signal } from '@/ui'

const when = (ms: number) => new Date(ms).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })

/** What a model is told when it is asked to change the copy: where it is, what may change, and how to build it. */
const BRIEF = (folder: string) =>
  `This folder (${folder}) is my own copy of Demido Studio's window: React and TypeScript, built with Vite. Its code is in apps/web/src, its page in apps/web/index.html, Demido's styles in brand/css; only those can change (what is installed and how it is built stay Demido's). When the change is done, build it with build_window, and tell me what you changed: I try it and decide whether to use it.\n\nWhat I would like: `

function act(p: Promise<unknown>, done?: string) {
  p.then(() => { if (done) toast(done, undefined, 'task-done'); void readOwn() }, (e: Error) => toast(e.message, undefined, 'task-failed'))
}

/** A change as a diff, its added lines and its taken-away ones in their own colours. */
function Diff({ text }: { text: string }) {
  return (
    <pre className="own__diff" aria-label="What changed">
      {text.split('\n').map((l, i) => <span key={i} data-kind={l.startsWith('+++') || l.startsWith('---') ? 'file' : l.startsWith('@@') ? 'at' : l.startsWith('+') ? 'add' : l.startsWith('-') ? 'take' : undefined}>{l}{'\n'}</span>)}
    </pre>
  )
}

function Candidate({ s }: { s: OwnStatus }) {
  const c = s.candidate!
  const [asking, setAsking] = useState(false)
  const [using, setUsing] = useState(false)
  const model = modelForApps()
  const ask = () => {
    if (!model) return
    setAsking(true)
    reviewOwn(model).then(() => void readOwn(), (e: Error) => toast(e.message, undefined, 'task-failed')).finally(() => setAsking(false))
  }
  const serious = c.review.demido.some((f) => f.serious) || c.review.verdict === 'unsafe'
  return (
    <section className="own__card" aria-label="A build waiting">
      <header className="own__card-head">
        <span className="d-type-headline">A build waiting</span>
        <span className="own__sub">{when(c.built_at)} · {c.changed.length === 1 ? 'one file changed' : `${c.changed.length} files changed`} from the version in use</span>
      </header>
      <p className="own__sub">Try it first: it opens in a tab of its own, with your sessions and everything else as they are. Using it makes it your window, here and in every window of Demido, until you go back.</p>
      <AuditShown audit={c.review} of="change" />
      <div className="own__acts">
        <Button onClick={() => window.open('/own-preview/', '_blank', 'noopener')}><Icon icon={ExternalLink} size="sm" />Try it</Button>
        {!c.review.model && (model
          ? <Button disabled={asking} onClick={ask}>{asking ? <Glyph name="task-running" busy /> : <Icon icon={ShieldCheck} size="sm" />}{asking ? 'A model is reading it…' : 'Ask a model to look at it'}</Button>
          : null)}
        <Button variant="primary" onClick={() => setUsing(true)}><Icon icon={Check} size="sm" />Use it</Button>
        <Button variant="ghost" onClick={() => act(throwAwayOwn(), 'Thrown away: your copy is as the version in use has it.')}><Icon icon={Trash2} size="sm" />Throw it away</Button>
      </div>
      {c.diff && <details className="d-disclosure" open={c.diff.length < 6000}><summary>What changed</summary><div className="d-disclosure__body"><Diff text={c.diff} /></div></details>}
      {using && (
        <Dialog open onOpenChange={(o) => !o && setUsing(false)} title="Use this build as your window?"
          text={`It runs as Demido's window itself, with all the window can do in Demido: unlike an app, it is not in a frame. Its policy still lets it reach only Demido.${serious ? ' Demido found something serious in it: read it first.' : ''} Demido's own window stays at /demido/, and you can go back here at any time.`}
          actions={<><Button onClick={() => setUsing(false)}>Cancel</Button><Button variant={serious ? 'danger' : 'primary'} onClick={() => { setUsing(false); act(takeOwnBuild(), 'Your window is in use. Reload a window to see it.') }}>Use it</Button></>} />
      )}
    </section>
  )
}

function Made({ s }: { s: OwnStatus }) {
  const navigate = useNavigate()
  const [starting, setStarting] = useState(false)
  const ask = async () => {
    if (!s.folder) return
    setStarting(true)
    try {
      const id = await newSession(firstModel())
      if (!id) return
      await changeSession(id, { folder: s.folder })
      useInsert.getState().put(id, BRIEF(s.folder))
      navigate(`/sessions/${encodeURIComponent(id)}`)
    } finally {
      setStarting(false)
    }
  }
  const busy = Boolean(s.working)
  const kinds = { added: FilePlus, changed: FilePen, deleted: FileMinus }
  return (
    <div className="own">
      {s.behind && (
        <Signal level="caution" actions={<Button size="sm" disabled={busy} onClick={() => act(carryOwn().then((r) => { if (r.unsettled.length) toast(`Carried. ${r.unsettled.length === 1 ? 'One file has' : `${r.unsettled.length} files have`} a change both sides made differently: settle it, or ask a model to.`, undefined, 'task-failed') }), 'Your changes are on Demido as it is now. Build it again to use it.')}><Icon icon={ArrowRightLeft} size="sm" />Carry your changes onto it</Button>}>
          Demido's window has moved on since your copy was made ({s.base_version} then, {s.version} now). Until your changes are carried onto it and built again, Demido's own window is used.
        </Signal>
      )}
      {s.unsettled.length > 0 && <Signal level="caution">These hold a change both you and Demido made differently, between <code>&lt;&lt;&lt;&lt;&lt;&lt;&lt; yours</code> and <code>&gt;&gt;&gt;&gt;&gt;&gt;&gt; Demido</code>: {s.unsettled.join(', ')}. Settle them (or ask a model to) before building.</Signal>}

      <section className="own__card" aria-label="Your copy">
        <header className="own__card-head">
          <span className="d-type-headline">Your copy</span>
          <span className="own__sub">{s.on && s.current ? `Your version ${s.current} is your window` : "Demido's own window is in use"}{s.tools ? ` · built with ${s.tools}` : ''}</span>
        </header>
        <div className="own__folder"><code>{s.folder}</code><Button size="sm" variant="ghost" iconOnly aria-label="Copy the folder's path" onClick={() => void navigator.clipboard.writeText(s.folder ?? '').then(() => toast('Copied.'))}><Icon icon={Copy} size="sm" /></Button></div>
        <div className="own__acts">
          <Button variant="primary" disabled={starting} onClick={() => void ask()}><Icon icon={MessageSquare} size="sm" />Ask a model to change it</Button>
          <Button disabled={busy || !s.changed.length} onClick={() => act(buildOwn())}><Icon icon={Hammer} size="sm" />Build it</Button>
          {s.changed.length > 0 && <Button variant="ghost" disabled={busy} onClick={() => act(throwAwayOwn(), 'Your copy is as the version in use has it.')}><Icon icon={Undo2} size="sm" />Throw away the changes</Button>}
        </div>
        {s.working && <p className="own__working"><Glyph name="task-running" busy /> {s.working.said}{s.working.done > 0 ? ` · ${(s.working.done / 1_000_000).toFixed(1)} MB` : ''}…</p>}
        {s.changed.length ? (
          <ul className="d-list own__files" aria-label="Changed since the version in use">
            {s.changed.map((c) => <li key={c.path} className="d-row"><span className="d-row__lead"><Icon icon={kinds[c.kind]} size="sm" /></span><span className="d-row__text"><span className="d-row__title"><code>{c.path}</code></span><span className="d-row__sub">{c.kind}</span></span></li>)}
          </ul>
        ) : <p className="own__sub">Nothing changed since the version in use.</p>}
        {s.refused.length > 0 && <Signal level="caution">The build does not take these, which are not the window's own code: {s.refused.join(', ')}. What is installed and how the window is built stay Demido's; put them back.</Signal>}
        {s.failed && <details className="d-disclosure" open><summary>The last build failed</summary><div className="d-disclosure__body"><pre className="d-code own__failed">{s.failed}</pre></div></details>}
      </section>

      {s.candidate && <Candidate s={s} />}

      <section className="own__card" aria-label="Versions">
        <header className="own__card-head"><span className="d-type-headline">Versions</span></header>
        <ul className="d-list">
          <li className="d-row">
            <span className="d-row__lead"><Icon icon={Play} size="sm" /></span>
            <span className="d-row__text"><span className="d-row__title">Demido's own window{!s.on ? ' · in use' : ''}</span><span className="d-row__sub">Always at <a href="/demido/" target="_blank" rel="noopener">/demido/</a>, and from a terminal: <code>demido own-window off</code></span></span>
            {s.on && <Button size="sm" variant="ghost" onClick={() => act(ownOff(), "Demido's own window is in use. Reload a window to see it.")}>Use Demido's own</Button>}
          </li>
          {s.versions.map((v) => (
            <li key={v.n} className="d-row">
              <span className="d-row__lead"><Icon icon={History} size="sm" /></span>
              <span className="d-row__text">
                <span className="d-row__title">Version {v.n}{s.on && s.current === v.n ? ' · in use' : ''}</span>
                <span className="d-row__sub">{when(v.made_at)} · {v.changed.length === 1 ? 'one file' : `${v.changed.length} files`} changed from Demido {v.base_version}{v.base_version !== s.version ? ': made for another Demido' : ''}</span>
              </span>
              {!(s.on && s.current === v.n) && v.base_version === s.version && <Button size="sm" variant="ghost" onClick={() => act(ownVersion(v.n), `Version ${v.n} is your window. Reload a window to see it.`)}>Use this one</Button>}
            </li>
          ))}
        </ul>
      </section>
    </div>
  )
}

function OwnPage() {
  const core = useCore()
  const status = useOwn((s) => s.status)
  const failed = useOwn((s) => s.failed)
  const [making, setMaking] = useState(false)
  useEffect(() => watchOwn(), [])
  if (core.state !== 'ready') return <Empty icon={Hammer} title="Your own Demido needs Demido running" text="Your copy of the window is kept, and built, by Demido's core." />
  if (!status) return <p className="app-empty">{failed ? "Demido's core is not answering." : <><Glyph name="task-running" busy /> Reading…</>}</p>
  return (
    <Page title="Your own Demido" lead="Demido's window, changed the way you want: by you, or by a model you ask. Demido builds it, shows you what changed and how it reads, and you decide whether to use it.">
      {!status.made ? (
        status.source ? (
          <section className="own__card own__intro">
            <p>Demido makes you a copy of its window's source (React and TypeScript, about 3 MB). Change it yourself, or ask a model: in a session that works in the copy, a model changes the code and builds it. You try each build before you use it, and can always go back.</p>
            <p className="own__sub">The first build downloads Demido's own copies of Node.js and pnpm (about 80 MB) and what the window is built with (about 200 MB), once. Builds run in Demido's sandbox, with no network. Only the window's code may change: what is installed and how it is built stay Demido's.</p>
            <div className="own__acts"><Button variant="primary" disabled={making} onClick={() => { setMaking(true); act(makeOwn().finally(() => setMaking(false)), 'Your copy is made.') }}>{making ? <Glyph name="task-running" busy /> : <Icon icon={Hammer} size="sm" />}Make your own copy</Button></div>
          </section>
        ) : <Empty icon={Hammer} title="This Demido came without its window's source" text="A release will carry it. Running Demido from its repository, the copy is made from there." />
      ) : <Made s={status} />}
    </Page>
  )
}

export const feature: Feature = { id: 'own', title: 'Your own Demido', icon: Hammer, group: 'system', order: 50, path: 'own', Page: OwnPage }
