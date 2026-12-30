/* The person's own folders (on Gmail, labels): made, renamed, deleted; and the trash and the spam, emptied. All of it is done
   on the server (DECISIONS Y21), and none of it to a folder the server keeps for something. */
import { useMemo, useState } from 'react'
import { FolderPlus, PencilLine, Search, Trash2 } from 'lucide-react'
import { coreSend } from '@/data/core'
import { refresh } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Select, Signal, type MenuEntry } from '@/ui'
import { plural } from '@/ui/format'
import { List, Row } from '@/ui/list'
import type { Mailbox, Place } from './mailbox'
import { moveTargets } from './list'
import { base, iconOf, labelOf, lastName, titleOf, type Folder, type Summary } from './words'
import { ALL } from './writing'

export type FolderAsk =
  | { kind: 'folder'; how: 'new'; account: string; within: Folder | null; /** Messages that go into it at once. */ ms?: Summary[]; /** Messages that get it as a label. */ label?: Summary[] }
  | { kind: 'folder'; how: 'rename' | 'delete'; account: string; folder: Folder }
  | { kind: 'empty'; place: Place }

const isLabels = (box: Mailbox, account: string) => { const a = box.accountOf(account); return Boolean(a && (a.has_labels || a.preset === 'gmail')) }
export const wordFor = (box: Mailbox, account: string) => (isLabels(box, account) ? 'label' : 'folder')

/** What can be done with the folder that is open, or pressed with the other button. */
export function folderMenu(box: Mailbox, place: Place, folder: Folder | null): MenuEntry[] {
  const account = place.sources[0]?.account
  if (!account || box.isPop(account)) return []
  const bin = place.role === 'trash' || place.role === 'junk', word = wordFor(box, account)
  return [
    ...(bin ? [{ kind: 'sep' } as MenuEntry, { label: `Empty ${place.label.toLowerCase()}…`, lead: <Icon icon={Trash2} size="sm" />, danger: true, disabled: !box.list.length && !place.unseen, onSelect: () => box.ask({ kind: 'empty', place }) } as MenuEntry] : []),
    ...(folder && !folder.role ? [
      { kind: 'sep' } as MenuEntry,
      { label: `New ${word} in it…`, lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => box.ask({ kind: 'folder', how: 'new', account, within: folder }) },
      { label: `Rename the ${word}…`, lead: <Icon icon={PencilLine} size="sm" />, onSelect: () => box.ask({ kind: 'folder', how: 'rename', account, folder }) },
      { label: `Delete the ${word}…`, lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => box.ask({ kind: 'folder', how: 'delete', account, folder }) } as MenuEntry,
    ] : []),
  ]
}

const again = (account: string) => { for (const of of [account, ALL]) { refresh(`email/${of}/folders`); refresh(`email/${of}/in/`) } }

export function FolderDialog({ box, ask, onClose }: { box: Mailbox; ask: Extract<FolderAsk, { kind: 'folder' }>; onClose: () => void }) {
  const { account } = ask, word = wordFor(box, account)
  const [name, setName] = useState(ask.how === 'rename' ? lastName(ask.folder) : '')
  const [within, setWithin] = useState(ask.how === 'new' ? ask.within?.name ?? '' : '')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const own = box.foldersOf(account).filter((f) => !f.role)
  const path = `${base(account)}/folders`
  const go = async () => {
    if (busy || (ask.how !== 'delete' && !name.trim())) return
    setBusy(true); setProblem(null)
    try {
      if (ask.how === 'new') {
        const made = await coreSend<string>('POST', path, { name: name.trim(), within: within || null })
        again(account)
        if (ask.label) { await box.relabel(ask.label, [made], []); await box.readFolders() }
        else if (ask.ms?.length) await box.move(ask.ms, () => ({ name: made, role: null }))
        else { await box.readFolders(); if (box.one) box.goTo(made) }
      } else if (ask.how === 'rename') {
        const now = await coreSend<string>('PUT', path, { name: ask.folder.name, to: name.trim() })
        again(account)
        await box.readFolders()
        if (box.place.id === ask.folder.name) box.goTo(now)
      } else {
        await coreSend('POST', `${path}/delete`, { name: ask.folder.name })
        if (box.place.id === ask.folder.name) box.goTo(box.inboxOf(account).folder)
        again(account)
        toast(`${labelOf(ask.folder)} is gone.`, undefined, 'task-done')
      }
      onClose()
    } catch (e) { setProblem((e as Error).message); setBusy(false) }
  }
  if (ask.how === 'delete') {
    const n = ask.folder.total ?? 0
    return (
      <Dialog open onOpenChange={(o) => !o && !busy && onClose()} title={`Delete the ${word} ${labelOf(ask.folder)}?`}
        text={word === 'label' ? 'It is taken off its messages. They stay where they are.' : n ? `${n === 1 ? 'The message' : `The ${plural(n, 'message')}`} in it ${n === 1 ? 'goes' : 'go'} to the trash, from where ${n === 1 ? 'it' : 'they'} can be had back.` : 'There is nothing in it.'}
        actions={<><Button disabled={busy} onClick={onClose}>Keep it</Button><Button variant="danger" disabled={busy} onClick={() => void go()}>{busy ? 'Deleting…' : 'Delete'}</Button></>}>
        {problem && <Signal level="caution">{problem}</Signal>}
      </Dialog>
    )
  }
  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()} title={ask.how === 'new' ? `New ${word}` : `Rename ${labelOf(ask.folder)}`}
      actions={<><Button disabled={busy} onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !name.trim()} onClick={() => void go()}>{busy ? 'Working…' : ask.how === 'new' ? 'Make it' : 'Rename'}</Button></>}>
      <form className="mail__form" onSubmit={(e) => { e.preventDefault(); void go() }}>
        <label className="d-field"><span className="d-field__label">Name</span><input className="d-input" autoFocus value={name} onChange={(e) => setName(e.target.value)} onFocus={(e) => e.target.select()} /></label>
        {ask.how === 'new' && own.length > 0 && <div className="d-field"><span className="d-field__label">In</span><Select label="In" value={within} onChange={setWithin} options={[{ value: '', label: 'Nothing: at the top' }, ...own.map((f) => ({ value: f.name, label: labelOf(f) }))]} /></div>}
        {problem && <Signal level="caution">{problem}</Signal>}
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}

/** Empties the trash or the spam, of one account or of all. */
export function EmptyDialog({ box, place, onClose }: { box: Mailbox; place: Place; onClose: () => void }) {
  const [busy, setBusy] = useState(false)
  const n = place.sources.reduce((all, s) => all + (box.foldersOf(s.account).find((f) => f.name === s.folder)?.total ?? 0), 0)
  const go = async () => {
    setBusy(true)
    let gone = 0
    for (const s of place.sources) {
      try { gone += await coreSend<number>('POST', `${base(s.account)}/folders/empty`, { name: s.folder }) } catch (e) { toast(`Not emptied. ${(e as Error).message}`, undefined, 'task-failed') }
      again(s.account)
    }
    if (box.openId) box.close()
    if (gone) toast(`${plural(gone, 'message')} deleted for good.`, undefined, 'task-done')
    onClose()
  }
  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()} title={`Empty ${place.label.toLowerCase()}?`} text={`${n > 0 ? `${n === 1 ? 'One message is' : `${plural(n, 'message')} are`}` : 'Everything in it is'} taken off the server${place.sources.length > 1 ? `, in ${place.sources.length} accounts` : ''}, also what is not listed here. ${n === 1 ? 'It' : 'They'} cannot be had back.`}
      actions={<><Button disabled={busy} onClick={onClose}>Keep them</Button><Button variant="danger" disabled={busy} onClick={() => void go()}>{busy ? 'Deleting…' : 'Delete for good'}</Button></>} />
  )
}

/** Any folder there is, found by its name: the first that fits is gone to with Enter. */
export function MoveDialog({ box, ms, onClose }: { box: Mailbox; ms: Summary[]; onClose: () => void }) {
  const [q, setQ] = useState('')
  const all = useMemo(() => moveTargets(box, ms), [])
  const words = q.trim().toLocaleLowerCase(), some = all.filter((t) => labelOf(t.folder).toLocaleLowerCase().includes(words))
  const accounts = [...new Set(ms.map((m) => m.account))]
  const go = (t: (typeof all)[number]) => { onClose(); void box.move(ms, t.to) }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={ms.length === 1 ? `Move “${titleOf(ms[0]!.subject)}”` : `Move ${plural(ms.length, 'message')}`} actions={<>
      {accounts.length === 1 && <Button onClick={() => box.ask({ kind: 'folder', how: 'new', account: accounts[0]!, within: null, ms })}><Icon icon={FolderPlus} size="sm" />New {wordFor(box, accounts[0]!)}…</Button>}
      <Button onClick={onClose}>Cancel</Button></>}>
      <form className="mail__form" onSubmit={(e) => { e.preventDefault(); if (some[0]) go(some[0]) }}>
        <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" autoFocus aria-label="Which folder" placeholder="Which folder?" value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={(e) => { if (e.key === 'ArrowDown') { e.preventDefault(); e.currentTarget.closest('form')?.querySelector<HTMLElement>('[data-item]')?.focus() } }} /></label>
        <div className="mail__pick"><List label="Folders">{some.map((t) => <Row key={t.folder.name} title={labelOf(t.folder)} lead={<Icon icon={iconOf(t.folder)} />} opens={false} onSelect={() => go(t)} />)}</List>
          {!some.length && <p className="mail__said">No folder is called that.</p>}</div>
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}
