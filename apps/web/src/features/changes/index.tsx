/* Changes (DECISIONS I21 to I24; research note 48, wave G): what models changed in Demido's window because the person
   asked, newest first, each under their words. A change is used once the person said yes to all of it, and is undone with
   one press, on its own; one that broke as it was drawn was put back already, with what broke. When Demido is updated, the
   changes are carried onto it, and one that no longer fits is set aside for a model to make again from the person's words.
   Demido's own window, without any change, is always at /demido/, and `demido changes off` turns them all off from a
   terminal. */
import { useEffect, useRef, useState } from 'react'
import type { LucideIcon } from 'lucide-react'
import { Check, CircleAlert, CircleCheck, CircleDashed, CircleHelp, Copy, ExternalLink, History, MessageSquare, RotateCcw, SearchX, ShieldCheck, SquareDashedMousePointer, Trash2, TriangleAlert, Undo2 } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { modelForApps } from '@/data/apps'
import { changeAgain, changeDiff, forgetChange, readChanges, reviewChange, undoChange, useChanges, useChangesAtAll, watchChanges, type WinChange, type WinChanges } from '@/data/changes'
import { useCore } from '@/data/core'
import { answers } from '@/data/find'
import { firstModel } from '@/data/model-choices'
import { useRead } from '@/data/read'
import { changeSession, newSession, say } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { AuditShown } from '@/desktop/audit'
import { openSession, rememberedChoice, startPointing } from '@/desktop/change-this'
import { FromTop, Inside, OnlyNarrow, Part, StayInList } from '@/features/tools/part'
import { Button, Dialog, Empty, Glyph, Icon, SettingRow, Signal, Skeleton, Switch, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { dayGroup, longTime, plural, shortTime } from '@/ui/format'
import { Fact, FactList, Find, Fold, Group, List, Place, Row, Some } from '@/ui/list'
import { Main, Screen, Side, useScreen } from '@/ui/screen'
import { useSearched } from '@/ui/searched'
import { Lines, piecesOf } from './diff'
import './changes.css'

function act(p: Promise<unknown>, done?: string) {
  return p.then(() => { if (done) toast(done, undefined, 'task-done'); void readChanges() }, (e: Error) => toast(e.message, undefined, 'task-failed'))
}

type Kind = 'used' | 'paused' | 'waits' | 'undone' | 'unused' | 'broke' | 'aside'
const KIND: Record<Kind, { words: string; icon: LucideIcon; tone?: 'success' | 'caution' | 'danger' }> = {
  used: { words: 'In use', icon: CircleCheck, tone: 'success' },
  paused: { words: 'Off with all changes', icon: CircleDashed },
  waits: { words: 'Waits for your yes', icon: CircleHelp, tone: 'caution' },
  undone: { words: 'Undone', icon: Undo2 },
  // One the person said no to, or was never asked about, says why it is not used.
  unused: { words: 'Not used', icon: CircleDashed },
  broke: { words: 'Broke, put back', icon: CircleAlert, tone: 'danger' },
  aside: { words: 'Set aside', icon: TriangleAlert, tone: 'caution' },
}
const kindOf = (c: WinChange, all: boolean): Kind => (c.making ? 'waits' : c.state === 'on' ? (all ? 'used' : 'paused') : c.state === 'failed' ? 'broke' : c.state === 'unsettled' ? 'aside' : c.why ? 'unused' : 'undone')
const SHOWN = [
  { id: 'used', label: 'In use', of: ['used', 'paused'] },
  { id: 'undone', label: 'Undone or not used', of: ['undone', 'unused'] },
  { id: 'look', label: 'Need a look', of: ['waits', 'broke', 'aside'] },
] satisfies { id: string; label: string; of: Kind[] }[]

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

/** What is being read by a model now, by the change's number: it goes on when another change is opened. */
const reading = new Set<number>()
function useLook(c: WinChange) {
  const [, again] = useState(0)
  const model = modelForApps()
  const look = () => {
    if (!model || reading.has(c.n)) return
    reading.add(c.n); again((n) => n + 1)
    void act(reviewChange(c.n, model)).finally(() => { reading.delete(c.n); again((n) => n + 1) })
  }
  return { asking: reading.has(c.n), look: c.review.model || !model ? undefined : look }
}

/** What can be done with a change, wherever it is shown. */
function menuOf(c: WinChange, forget: (c: WinChange) => void, look?: () => void): MenuEntry[] {
  const can: MenuEntry[] = []
  if (!c.making && c.state === 'on') can.push({ label: 'Undo', lead: <Icon icon={Undo2} />, onSelect: () => void act(undoChange(c.n), 'Undone.') })
  if (!c.making && c.state === 'off') can.push({ label: c.why ? 'Use it' : 'Use it again', lead: <Icon icon={Check} />, onSelect: () => void act(changeAgain(c.n), c.why ? 'In use.' : 'In use again.') })
  if (!c.making && c.state !== 'on') can.push({ label: 'Ask a model to make it again', lead: <Icon icon={RotateCcw} />, onSelect: () => void makeAgain(c) })
  if (c.session) can.push({ label: 'Open its session', lead: <Icon icon={MessageSquare} />, onSelect: () => void openSession(c.session!) })
  if (look) can.push({ label: 'Ask a model to look at it', lead: <Icon icon={ShieldCheck} />, onSelect: look })
  can.push({ label: 'Copy your words', lead: <Icon icon={Copy} />, onSelect: () => void copyText(c.said) })
  if (!c.making && c.state !== 'on') can.push({ kind: 'sep' }, { label: 'Forget it…', lead: <Icon icon={Trash2} />, danger: true, onSelect: () => forget(c) })
  return can
}

/* ───────── one change ───────── */

function ChangePage({ c, on, forget }: { c: WinChange; on: boolean; forget: (c: WinChange) => void }) {
  const kind = kindOf(c, on), is = KIND[kind]
  const { asking, look } = useLook(c)
  const { size } = useScreen()
  // The head says the words already; they are said again only where it has no room for all of them.
  const long = c.said.length > (size === 'narrow' ? 24 : 60) || c.said.includes('\n')
  // Named by when it was changed too: one that is still being made is read again as it grows.
  const { data: diff, error, again } = useRead<string>(`window/changes/${c.n}/diff/${c.changed_at}`, () => changeDiff(c.n))
  const pieces = diff === undefined ? null : piecesOf(diff)
  return (
    <Main title={c.said} menu={menuOf(c, forget, look)}
      actions={c.making ? (c.session && <Button size="sm" variant="primary" onClick={() => void openSession(c.session!)}><Icon icon={MessageSquare} size="sm" />Answer in its session</Button>)
        : c.state === 'on' ? <Button size="sm" onClick={() => void act(undoChange(c.n), 'Undone.')}><Icon icon={Undo2} size="sm" />Undo</Button>
        : c.state === 'off' ? <Button size="sm" variant="primary" onClick={() => void act(changeAgain(c.n), c.why ? 'In use.' : 'In use again.')}><Icon icon={Check} size="sm" />{c.why ? 'Use it' : 'Use it again'}</Button>
        : <Button size="sm" variant="primary" onClick={() => void makeAgain(c)}><Icon icon={RotateCcw} size="sm" />Make it again</Button>}>
      <Inside>
        <div className="chg__start">
          <p className="chg__state" data-tone={is.tone}><Icon icon={is.icon} />{is.words}</p>
          {long && <blockquote className="chg__said" dir="auto">{c.said}</blockquote>}
          {c.why && <Signal level={c.state === 'failed' ? 'error' : c.state === 'unsettled' ? 'caution' : 'note'}>{c.why}</Signal>}
          {c.state !== 'on' && !c.making && (c.review.verdict === 'unsafe' || c.review.demido.some((f) => f.serious)) && <Signal level="warning">Something serious was found in it. Read what, below, before you use it.</Signal>}
          {kind === 'paused' && <Signal level="note" actions={<Button size="sm" onClick={() => void act(useChangesAtAll(true), 'The changes are used again.')}>Use the changes</Button>}>All changes are off now, so this one is not drawn.</Signal>}
        </div>
        {c.summary && c.summary !== c.said && <Part title="What the model says it did"><p className="chg__summary" dir="auto">{c.summary}</p></Part>}
        <Part title="What was found in it" end={(look || asking) && <Button size="sm" disabled={asking} onClick={look}>{asking ? <Glyph name="task-running" busy /> : <Icon icon={ShieldCheck} size="sm" />}{asking ? 'A model is reading it…' : 'Ask a model to look at it'}</Button>}>
          <AuditShown audit={c.review} of="change" />
        </Part>
        <Part title="What it changes">
          {error && !pieces ? <Signal level="error" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>What it changes could not be read. {error}</Signal>
            : !pieces ? <Skeleton rows={4} />
            : c.files.map((f) => {
              const piece = pieces.find((p) => p.path === f.path)
              return (
                <section key={f.path} className="chg__file" aria-label={f.path}>
                  <header><code>{f.path}</code><span>{f.new ? 'New file, ' : ''}<b data-kind="add">+{f.added}</b> <b data-kind="take">−{f.removed}</b></span></header>
                  {piece ? <Lines piece={piece} /> : <p className="chg__none">Its lines are not kept.</p>}
                </section>
              )
            })}
        </Part>
      </Inside>
    </Main>
  )
}

function Details({ c }: { c: WinChange }) {
  const added = c.files.reduce((n, f) => n + f.added, 0), removed = c.files.reduce((n, f) => n + f.removed, 0)
  return (
    <Fold id="changes.facts" title="About">
      <FactList>
        <Fact name="Made" title={longTime(c.made_at)}>{shortTime(c.made_at)}</Fact>
        {c.changed_at !== c.made_at && <Fact name="Last changed" title={longTime(c.changed_at)}>{shortTime(c.changed_at)}</Fact>}
        <Fact name="By">{c.by}</Fact>
        <Fact name="Files">{c.files.length}</Fact>
        <Fact name="Lines">{`${added} added, ${removed} taken away`}</Fact>
        {c.carried && c.state === 'on' && <Fact name="Carried" title="Demido was updated since, and this change was carried onto the new version.">Onto this Demido</Fact>}
      </FactList>
    </Fold>
  )
}

/* ───────── all of them ───────── */

function AllPage({ list }: { list: WinChanges }) {
  const used = list.changes.filter((c) => c.state === 'on' && !c.making).length
  return (
    <Main title="All changes" actions={list.can ? <Button size="sm" variant="primary" onClick={startPointing}><Icon icon={SquareDashedMousePointer} size="sm" />Change this</Button> : undefined}>
      <Inside>
        {!list.can && <Signal level="caution">This Demido came without its window’s source, so its window cannot be changed here. A build of the window ships it beside itself.</Signal>}
        <p className="app-page__lead chg__lead">Demido’s window, changed the way you ask. Point at a part of it with Change this, or ask in any session: “move this button to the bottom right”, “group these by date”. You see all of a change, and are asked, before it is used.</p>
        {!list.changes.length && list.can && <Empty compact icon={SquareDashedMousePointer} title="No changes yet" text="Press Change this (Ctrl+Shift+E), point at what you want different, and say how. Or ask in any session." />}
        <div className="d-settings">
          <SettingRow icon={History} label="Use the changes" desc={list.on ? (used ? `${plural(used, 'change is', 'changes are')} in use. Turned off, you see Demido’s own window, and nothing is lost.` : 'None is in use now.') : 'Off: this is Demido’s own window. Each change is as you left it when you turn them on again.'}>
            <Switch checked={list.on} onChange={(on) => void act(useChangesAtAll(on), on ? 'The changes are used again.' : 'Demido’s own window, without the changes.')} label="Use the changes" />
          </SettingRow>
          <SettingRow icon={ExternalLink} label="Demido’s own window" desc="Always there without any change, should one ever be in your way.">
            <a className="d-button d-button--sm" href="/demido/" target="_blank" rel="noopener">Open it</a>
          </SettingRow>
          <SettingRow icon={Copy} label="From a terminal" desc={<><code>demido changes off</code> turns them all off, even when the window does not open.</>}>
            <Button size="sm" onClick={() => void copyText('demido changes off')}>Copy</Button>
          </SettingRow>
        </div>
      </Inside>
    </Main>
  )
}

export function ChangesPage() {
  const core = useCore()
  const list = useChanges((s) => s.list)
  const failed = useChanges((s) => s.failed)
  const [chosen, setChosen] = useState<number | 'all' | null>(null)
  const [forgetting, setForgetting] = useState<WinChange | null>(null)
  const [q, setQ] = useSearched()
  const [only, setOnly] = useState<string[]>([])
  useEffect(() => watchChanges(), [])
  // What was open last: a change that is forgotten leaves a narrow window on the page of them all, not on nothing.
  const place = useRef<string>(undefined)
  if (chosen !== null) place.current = String(chosen)

  if (core.state !== 'ready') return <Empty icon={SquareDashedMousePointer} title="Changes need Demido running" text="A model changes Demido’s window through Demido’s core, which keeps every change." />
  const unread = failed && <Signal level="error" actions={<Button size="sm" onClick={() => void readChanges()}>Try again</Button>}>{list ? 'This may be out of date: Demido did not answer.' : 'The changes could not be read: Demido did not answer.'}</Signal>
  const open = list?.changes.find((c) => c.n === chosen)
  const needle = q.trim()
  const wanted = SHOWN.filter((s) => only.includes(s.id)).flatMap((s) => s.of as Kind[])
  const shown = (list?.changes ?? []).filter((c) => (!wanted.length || wanted.includes(kindOf(c, list!.on))) && (!needle || answers(needle, c.said, `${c.summary} ${c.by} ${c.files.map((f) => f.path).join(' ')}`)))
  const days = new Map<string, WinChange[]>()
  for (const c of shown) { const d = dayGroup(c.made_at); days.set(d, [...(days.get(d) ?? []), c]) }

  return (
    <Screen name="changes" className="chg" start="list" place={place.current} details={open && <Details c={open} />}>
      <Side icon={SquareDashedMousePointer} title="Changes"
        actions={list?.can && <OnlyNarrow><Tip label="Change this (Ctrl+Shift+E)"><Button size="sm" variant="ghost" iconOnly aria-label="Change this" onClick={startPointing}><Icon icon={SquareDashedMousePointer} /></Button></Tip></OnlyNarrow>}
        find={<Find value={q} onChange={setQ} label="Search changes" onEnter={() => { if (shown.length) setChosen(shown[0].n) }} onClear={() => { setQ(''); setOnly([]) }}
          filters={SHOWN.map((s) => ({ id: s.id, label: s.label, on: only.includes(s.id), toggle: () => setOnly(only.includes(s.id) ? only.filter((x) => x !== s.id) : [...only, s.id]) }))} />}>
        <FromTop words={`${needle}/${only.join()}`} />
        <StayInList left={list?.changes.length ?? 0} />
        {unread && (list ? unread : <OnlyNarrow>{unread}</OnlyNarrow>)}
        {!list ? !failed && <Skeleton rows={5} lead /> : (
          <List label="Changes">
            {!needle && !only.length && <Place icon={History} name="All changes" count={list.changes.length} current={!open} onSelect={() => setChosen('all')} />}
            {[...days].map(([day, of]) => (
              <Group key={day} label={day}><Some key={needle} of={of} open={(c) => c.n === open?.n}>{(c) => {
                const is = KIND[kindOf(c, list.on)]
                return <Row key={c.n} lead={<span className="chg__lead-icon" data-tone={is.tone}><Icon icon={is.icon} /></span>} title={c.said} name={`${c.said}, ${is.words}`} sub={is.words} end={shortTime(c.made_at)} quiet={!c.making && c.state === 'off'} current={c === open} menu={menuOf(c, setForgetting)} onSelect={() => setChosen(c.n)} />
              }}</Some></Group>
            ))}
            {!list.changes.length && list.can && <OnlyNarrow><Empty compact icon={SquareDashedMousePointer} title="No changes yet" text="Point at what you want different, and say how." action={<Button size="sm" onClick={startPointing}>Change this</Button>} /></OnlyNarrow>}
            {list.changes.length > 0 && !shown.length && (needle || only.length > 0) && <Empty compact icon={SearchX} title={needle ? `No change answers to “${needle}”` : 'No change is like that'} action={<Button size="sm" onClick={() => { setQ(''); setOnly([]) }}>Show all changes</Button>} />}
          </List>
        )}
      </Side>
      {open ? <ChangePage key={open.n} c={open} on={list!.on} forget={setForgetting} /> : list ? <AllPage list={list} /> : <Main title="All changes"><Inside>{unread || <Skeleton rows={4} />}</Inside></Main>}
      {forgetting && (
        <Dialog open onOpenChange={(o) => !o && setForgetting(null)} title="Forget this change?" text={`“${forgetting.said.length > 160 ? `${forgetting.said.slice(0, 158)}…` : forgetting.said}” and what it changed are deleted, so it cannot be used again. Your window stays as it is.`}
          actions={<><Button onClick={() => setForgetting(null)}>Cancel</Button><Button variant="danger" onClick={() => { const { n } = forgetting; setForgetting(null); void act(forgetChange(n), 'Forgotten.') }}>Forget it</Button></>} />
      )}
    </Screen>
  )
}

export const feature: Feature = { id: 'changes', title: 'Changes', icon: SquareDashedMousePointer, group: 'system', order: 50, path: 'changes', Page: ChangesPage }
