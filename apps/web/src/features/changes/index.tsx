/* Changes (DECISIONS I21 to I24; research note 48, wave G): what models changed in Demido's window because the person
   asked, each with their words. A change is used once the person said yes to all of it, and is undone with one press,
   on its own; one that broke as it was drawn was put back already, with what broke. When Demido is updated, the changes
   are carried onto it, and one that no longer fits is set aside for a model to make again from the person's words.
   Demido's own window, without any change, is always at /demido/, and `demido changes off` turns them all off from a
   terminal. */
import { useEffect, useState } from 'react'
import { Check, MessageSquare, RotateCcw, ShieldCheck, SquareDashedMousePointer, Trash2, Undo2 } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { useCore } from '@/data/core'
import { modelForApps } from '@/data/apps'
import { changeAgain, changeDiff, forgetChange, readChanges, reviewChange, undoChange, useChanges, useChangesAtAll, watchChanges, type WinChange } from '@/data/changes'
import { changeSession, newSession, say } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { AuditShown } from '@/desktop/audit'
import { openSession, rememberedChoice, startPointing } from '@/desktop/change-this'
import { firstModel } from '@/data/model-choices'
import { Button, Empty, Glyph, Icon, Page, Signal, Switch } from '@/ui'

const when = (ms: number) => new Date(ms).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })

function act(p: Promise<unknown>, done?: string) {
  p.then(() => { if (done) toast(done, undefined, 'task-done'); void readChanges() }, (e: Error) => toast(e.message, undefined, 'task-failed'))
}

const STATE: Record<WinChange['state'], { words: string; tone?: 'caution' | 'danger' }> = {
  on: { words: 'In use' },
  off: { words: 'Undone' },
  failed: { words: 'Broke, put back', tone: 'danger' },
  unsettled: { words: 'Set aside', tone: 'caution' },
}

/** A change as a diff, its added lines and its taken-away ones in their own colours. */
function Diff({ text }: { text: string }) {
  return (
    <pre className="chg__diff" aria-label="What changed">
      {text.split('\n').map((l, i) => <span key={i} data-kind={l.startsWith('+++') || l.startsWith('---') ? 'file' : l.startsWith('@@') ? 'at' : l.startsWith('+') ? 'add' : l.startsWith('-') ? 'take' : undefined}>{l}{'\n'}</span>)}
    </pre>
  )
}

/** A model asked to make a change again, from the person's words, on the window as it is now. */
async function makeAgain(c: WinChange) {
  const choice = rememberedChoice()
  const id = await newSession(choice.model ?? firstModel())
  if (!id) return
  await changeSession(id, { title: `Change again: ${c.said.length > 50 ? `${c.said.slice(0, 48)}…` : c.said}`, ...(choice.thinking ? { thinking: choice.thinking } : {}) })
  const why = c.why ? ` It was set aside: ${c.why}` : ''
  // The first model's own account of it is left out: this goes in the person's words, and what is not theirs is not in them.
  if (await say(id, `${c.said}\n\n(I asked for this change to Demido's window before.${why} Make it again on the window as it is now, with find_in_window, read_window_file and change_window.)`)) {
    void openSession(id)
  }
}

function Card({ c }: { c: WinChange }) {
  const [diff, setDiff] = useState<string | null>(null)
  const [asking, setAsking] = useState(false)
  const model = modelForApps()
  // One the person said no to, or was never asked about, says why it is not used.
  const never = c.state === 'off' && !!c.why
  const state = c.making ? { words: 'Waits for your yes', tone: undefined } : never ? { words: 'Not used', tone: undefined } : STATE[c.state]
  const look = () => {
    if (!model) return
    setAsking(true)
    reviewChange(c.n, model).then(() => void readChanges(), (e: Error) => toast(e.message, undefined, 'task-failed')).finally(() => setAsking(false))
  }
  const lines = c.files.reduce((n, f) => n + f.added + f.removed, 0)
  return (
    <section className="chg__card" aria-label={`Change ${c.n}`} data-state={c.state}>
      <header className="chg__head">
        <span className="chg__said">“{c.said}”</span>
        <span className="d-badge" data-tone={state.tone}>{state.words}</span>
      </header>
      {c.summary && <p className="chg__summary">{c.summary}</p>}
      <p className="chg__sub">
        {when(c.made_at)} · by {c.by} · {c.files.length === 1 ? <code>{c.files[0].path}</code> : `${c.files.length} files`} · {lines} {lines === 1 ? 'line' : 'lines'}{c.carried && c.state === 'on' ? ' · carried onto this Demido' : ''}
      </p>
      {c.why && <Signal level={c.state === 'failed' ? 'error' : never ? 'note' : 'caution'}>{c.why}</Signal>}
      <div className="chg__acts">
        {c.state === 'on' && !c.making && <Button onClick={() => act(undoChange(c.n), 'Undone.')}><Icon icon={Undo2} size="sm" />Undo</Button>}
        {c.state === 'off' && !c.making && <Button onClick={() => act(changeAgain(c.n), never ? 'In use.' : 'In use again.')}><Icon icon={Check} size="sm" />{never ? 'Use it' : 'Use it again'}</Button>}
        {(c.state === 'unsettled' || c.state === 'failed') && <Button variant="primary" onClick={() => void makeAgain(c)}><Icon icon={RotateCcw} size="sm" />Ask a model to make it again</Button>}
        {c.session && <Button variant="ghost" onClick={() => void openSession(c.session!)}><Icon icon={MessageSquare} size="sm" />Its session</Button>}
        {!c.review.model && model && <Button variant="ghost" disabled={asking} onClick={look}>{asking ? <Glyph name="task-running" busy /> : <Icon icon={ShieldCheck} size="sm" />}{asking ? 'A model is reading it…' : 'Ask a model to look at it'}</Button>}
        {c.state !== 'on' && !c.making && <Button variant="ghost" onClick={() => act(forgetChange(c.n), 'Forgotten.')}><Icon icon={Trash2} size="sm" />Forget it</Button>}
      </div>
      <details className="d-disclosure" onToggle={(e) => { if ((e.target as HTMLDetailsElement).open && diff === null) void changeDiff(c.n).then(setDiff, () => setDiff('')) }}>
        <summary>What it changes</summary>
        <div className="d-disclosure__body">
          <AuditShown audit={c.review} of="change" />
          {diff === null ? <p className="chg__sub"><Glyph name="task-running" busy /> Reading…</p> : <Diff text={diff} />}
        </div>
      </details>
    </section>
  )
}

function ChangesPage() {
  const core = useCore()
  const list = useChanges((s) => s.list)
  const failed = useChanges((s) => s.failed)
  useEffect(() => watchChanges(), [])
  if (core.state !== 'ready') return <Empty icon={SquareDashedMousePointer} title="Changes need Demido running" text="A model changes Demido's window through Demido's core, which keeps every change." />
  if (!list) return <p className="app-empty">{failed ? "Demido's core is not answering." : <><Glyph name="task-running" busy /> Reading…</>}</p>
  return (
    <Page
      title="Changes"
      lead="Demido's window, changed the way you ask. Point at a part of it with Change this, or ask in any session (“move this button to the bottom right”, “group these by date”): a model changes that part, and Demido shows you all of the change and asks you before it is used. Each change can be undone on its own."
      actions={list.can ? <Button variant="primary" onClick={startPointing}><Icon icon={SquareDashedMousePointer} size="sm" />Change this</Button> : undefined}
    >
      <div className="chg">
        {!list.can && <Signal level="caution">This Demido came without its window's source, so its window cannot be changed here. A build of the window ships it beside itself.</Signal>}
        <div className="chg__use">
          <Switch checked={list.on} onChange={(on) => act(useChangesAtAll(on), on ? 'The changes are used again.' : "Demido's own window, without the changes.")} label="Use the changes" />
          <span className="chg__sub">Demido's own window, without any change, is always at <a href="/demido/" target="_blank" rel="noopener">/demido/</a>; from a terminal, <code>demido changes off</code> turns them all off.</span>
        </div>
        {list.changes.length === 0 ? (
          <Empty icon={SquareDashedMousePointer} title="No changes yet" text="Press Change this (Ctrl+Shift+E), point at what you want different, and say how. Or ask in any session." />
        ) : (
          list.changes.map((c) => <Card key={c.n} c={c} />)
        )}
      </div>
    </Page>
  )
}

export const feature: Feature = { id: 'changes', title: 'Changes', icon: SquareDashedMousePointer, group: 'system', order: 50, path: 'changes', Page: ChangesPage }
