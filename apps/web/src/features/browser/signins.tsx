/* The person's sets of sign-ins: made, renamed, deleted (for good, with every site signed out), and the one new sessions
   use. */
import { useState } from 'react'
import { KeyRound, PenLine, Plus, Trash2, UserLock, Users } from 'lucide-react'
import { addProfile, keepAlone, nameOf, newSessionsUse, readProfiles, removeProfile, renameProfile, useBrowser, type Profile } from '@/data/browser'
import { setSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Select, Signal } from '@/ui'
import { shortSize } from '@/ui/format'
import { Row } from '@/ui/list'
import { AloneDialog } from './sound'

export function SignIns({ onClose }: { onClose: () => void }) {
  const profiles = useBrowser((s) => s.profiles)
  const byDefault = useBrowser((s) => s.byDefault)
  const [naming, setNaming] = useState('')
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null)
  const [deleting, setDeleting] = useState<Profile | null>(null)
  const [alone, setAlone] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const kept = (profiles ?? []).filter((p) => !p.private)
  const add = async () => {
    try { await addProfile(naming.trim()); setNaming(''); setProblem(null); void readProfiles() } catch (e) { setProblem((e as Error).message) }
  }
  const rename = async () => {
    if (!renaming?.name.trim()) return
    try { await renameProfile(renaming.id, renaming.name.trim()); setRenaming(null); setProblem(null); void readProfiles() } catch (e) { setProblem((e as Error).message) }
  }
  const share = async (p: Profile) => {
    try { await keepAlone(p.id, false); setProblem(null); toast(`Sessions can use ${p.name} again. Its tabs are not heard any more.`, undefined, 'task-done'); void readProfiles() } catch (e) { setProblem((e as Error).message) }
  }
  const remove = async (p: Profile) => {
    setDeleting(null)
    try { await removeProfile(p.id); setProblem(null); toast(`${p.name} deleted, with its sign-ins.`, undefined, 'task-done'); void readProfiles() } catch (e) { setProblem((e as Error).message) }
  }
  return (
    <Dialog wide open onOpenChange={(o) => !o && onClose()} title="Sets of sign-ins"
      text="Each is a browser of its own: what you sign in to there is kept, for you and for every session that uses it; one that is yours alone no session uses, and its tabs are heard. Private has nothing of yours, and forgets everything when its tabs close."
      actions={<Button variant="primary" onClick={onClose}>Done</Button>}>
      <div className="br-signs">
        <div className="d-items">
          {kept.map((p) => renaming?.id === p.id
            ? <form key={p.id} onSubmit={(e) => { e.preventDefault(); void rename() }}>
                <input className="d-input br-wide" autoFocus value={renaming.name} aria-label="Its name" onChange={(e) => setRenaming({ id: p.id, name: e.target.value })} onFocus={(e) => e.currentTarget.select()}
                  onKeyDown={(e) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setRenaming(null) } }} />
              </form>
            : <Row key={p.id} lead={<Icon icon={KeyRound} size="sm" />} title={p.name} sub={`${p.size ? `${shortSize(p.size)} kept` : 'Nothing kept yet'}${p.alone ? ' · yours alone' : p.id === byDefault ? ' · new sessions use it' : ''}`} opens={false}
                onSelect={() => setRenaming({ id: p.id, name: p.name })} menu={[
                  { label: 'Rename', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => setRenaming({ id: p.id, name: p.name }) },
                  p.alone ? { label: 'Let sessions use it', lead: <Icon icon={Users} size="sm" />, onSelect: () => void share(p) } : { label: 'Make it yours alone…', lead: <Icon icon={UserLock} size="sm" />, onSelect: () => setAlone(p.id) },
                  { kind: 'sep' },
                  { label: 'Delete…', danger: true, lead: <Icon icon={Trash2} size="sm" />, onSelect: () => setDeleting(p) },
                ]} />)}
        </div>
        <form className="br-signs__new" onSubmit={(e) => { e.preventDefault(); if (naming.trim()) void add() }}>
          <input className="d-input" placeholder="A new set: Work, Family…" aria-label="A new set of sign-ins" value={naming} onChange={(e) => { setNaming(e.target.value); setProblem(null) }} />
          <Button type="submit" disabled={!naming.trim()}><Icon icon={Plus} size="sm" />Make it</Button>
        </form>
        <div className="br-signs__default">
          <span>New sessions use</span>
          <Select label="New sessions use" value={byDefault} onChange={(v) => setSetting('browser.profile', v)} options={newSessionsUse(profiles, byDefault)} />
        </div>
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
      {alone && <AloneDialog profile={alone} onClose={() => setAlone(null)} />}
      {deleting && (
        <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={`Delete the sign-ins in ${deleting.name}?`}
          text={`Every site signed in to there is signed out, for good: its cookies, its storage and its history are deleted from this computer (${deleting.size ? shortSize(deleting.size) : 'nothing kept yet'}). The sessions that used it use ${nameOf(profiles, byDefault === deleting.id ? 'mine' : byDefault)} from then on.`}
          actions={<><Button onClick={() => setDeleting(null)}>Cancel</Button><Button variant="danger" onClick={() => void remove(deleting)}>Delete for good</Button></>} />
      )}
    </Dialog>
  )
}
