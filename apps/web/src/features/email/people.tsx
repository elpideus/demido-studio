/* The people (DECISIONS Y30): the person's own list, and whoever they have mail with. Each with what is kept about them: a
   name, a note, whether pictures in their mail are loaded, whether their mail goes to the spam. Kept in Demido alone; a file
   every address book reads (vCard) brings them in and out. */
import { useRef, useState } from 'react'
import { Ban, Copy, Download, Ellipsis, Image, Mail, PenLine, Pencil, Search, SearchX, Upload, UserMinus, UserPlus, Users } from 'lucide-react'
import { coreSend, problemOf } from '@/data/core'
import { refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Menu, Signal, Skeleton, Switch, Tip, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { longTime, plural, shortTime } from '@/ui/format'
import { Face, Fact, FactList, Find, Group, List, Row, Some } from '@/ui/list'
import { Main, Mid } from '@/ui/screen'
import type { Answers } from './answer'
import type { Mailbox } from './mailbox'
import { peoplePath, type Known } from './to'
import { isAddress, written, type Person } from './words'

const PATH = '/email/people'
const one = (address: string) => `${PATH}/${encodeURIComponent(address)}`
const wrong = (what: string) => (e: Error) => { toast(`${what} ${e.message}`, undefined, 'task-failed') }

/** Whether pictures in somebody's mail are loaded, and whether it goes to the spam. `false`: it could not be changed. */
export const treat = (address: string, how: { pictures?: boolean; blocked?: boolean }): Promise<boolean> => coreSend('POST', one(address), how).then(() => { refresh(PATH); return true }, (e: Error) => { wrong('Not changed.')(e); return false })
/** Keeps somebody in the person's own list. `was`: the address they had there, where that is another now. */
const keepPerson = (person: Person & { note?: string }, was: string | null) => coreSend<Known>('PUT', PATH, { person: { address: person.address.trim(), name: person.name.trim(), note: person.note?.trim() ?? '' }, was }).then((p) => { refresh(PATH); return p })
const forgetPerson = (p: Known) => coreSend('DELETE', one(p.address)).then(() => { refresh(PATH); toast(`${p.name || p.address} is not in your list any more.`, { label: 'Undo', run: () => void keepPerson(p, null).catch(wrong('Not kept.')) }, 'task-done') }, wrong('Not changed.'))

export function PersonDialog({ person, onClose, onKept }: { person: Person & { note?: string; mine?: boolean }; onClose: () => void; onKept?: (p: Known) => void }) {
  const [p, setP] = useState({ name: person.name, address: person.address, note: person.note ?? '' })
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const go = async () => {
    if (!isAddress(p.address) || busy) return
    setBusy(true); setProblem(null)
    try { const kept = await keepPerson(p, person.mine && person.address ? person.address : null); toast(`${kept.name || kept.address} is in your list.`, undefined, 'task-done'); onKept?.(kept); onClose() } catch (e) { setProblem((e as Error).message); setBusy(false) }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && !busy && onClose()} title={person.mine ? 'Change this person' : person.address ? 'Keep in my people' : 'New person'} actions={<><Button disabled={busy} onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !isAddress(p.address)} onClick={() => void go()}>{busy ? 'Keeping…' : 'Keep'}</Button></>}>
      <form className="mail__form" onSubmit={(e) => { e.preventDefault(); void go() }}>
        <label className="d-field"><span className="d-field__label">Name</span><input className="d-input" autoFocus value={p.name} onChange={(e) => setP({ ...p, name: e.target.value })} /></label>
        <label className="d-field"><span className="d-field__label">Address</span><input className="d-input" type="email" placeholder="name@example.com" value={p.address} onChange={(e) => setP({ ...p, address: e.target.value })} /></label>
        <label className="d-field"><span className="d-field__label">Note</span><textarea className="d-input" rows={3} placeholder="Where you know them from, a phone number…" value={p.note} onChange={(e) => setP({ ...p, note: e.target.value })} /><span className="d-field__help">Only you see it, and it is searched too.</span></label>
        {problem && <Signal level="caution">{problem}</Signal>}
        <button type="submit" hidden />
      </form>
    </Dialog>
  )
}

/** Whoever is shown: chosen in the list, kept while this window is open. */
export interface Shown { q: string; setQ: (q: string) => void; mine: boolean; setMine: (on: boolean) => void; address: string | null; show: (address: string | null) => void }
export function usePeople(): Shown {
  const [q, setQ] = useState(''), [mine, setMine] = useState(false), [address, show] = useState<string | null>(null)
  return { q, setQ, mine, setMine, address, show }
}

export function People({ box, answers, at }: { box: Mailbox; answers: Answers; at: Shown }) {
  const { data: people, error, again } = useRead<Known[]>(peoplePath(at.q.trim(), at.mine, 2000))
  const [adding, setAdding] = useState(false)
  const file = useRef<HTMLInputElement>(null)
  const take = async (f: File | undefined) => {
    if (!f) return
    try {
      const res = await fetch(`/api/v1${PATH}-file`, { method: 'POST', body: await f.text() })
      if (!res.ok) throw await problemOf(res)
      const n = (await res.json()) as number
      toast(n ? `${plural(n, 'person', 'people')} taken in from ${f.name}.` : `Nobody with an address in ${f.name}.`, undefined, 'task-done')
      refresh(PATH)
    } catch (e) { wrong('Not taken in.')(e as Error) }
    if (file.current) file.current.value = ''
  }
  const menu = (p: Known): MenuEntry[] => [
    { label: 'Write to them', lead: <Icon icon={PenLine} size="sm" />, onSelect: () => answers.write({ to: `${written(p)}, ` }) },
    { label: 'Find their mail', lead: <Icon icon={Search} size="sm" />, onSelect: () => findMail(box, p) },
    { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(p.address) },
    { kind: 'sep' },
    { label: p.mine ? 'Change…' : 'Keep in my people…', lead: <Icon icon={p.mine ? Pencil : UserPlus} size="sm" />, onSelect: () => box.ask({ kind: 'person', person: p }) },
    p.blocked ? { label: 'Do not block any more', lead: <Icon icon={Ban} size="sm" />, onSelect: () => void treat(p.address, { blocked: false }) } : { label: 'Block…', lead: <Icon icon={Ban} size="sm" />, danger: true, onSelect: () => box.ask({ kind: 'block', person: p, ms: [] }) },
    ...(p.mine ? [{ label: 'Take out of my people', lead: <Icon icon={UserMinus} size="sm" />, danger: true, onSelect: () => void forgetPerson(p) } as MenuEntry] : []),
  ]
  const row = (p: Known) => <Row key={p.address} title={p.name || p.address} sub={p.name ? p.address : undefined} end={p.last_at ? <time title={longTime(p.last_at)}>{shortTime(p.last_at)}</time> : undefined} badge={p.blocked && <span className="mail__signs"><Icon icon={Ban} size="sm" label="Blocked" /></span>} lead={<Face name={p.name || p.address} seed={p.address} />} current={at.address === p.address} quiet={p.blocked} onSelect={() => at.show(p.address)} menu={menu(p)} />
  const mine = people?.filter((p) => p.mine) ?? [], others = people?.filter((p) => !p.mine) ?? []
  return (
    <Mid label="People" find={<Find value={at.q} onChange={at.setQ} label="Search people" filters={[{ id: 'mine', label: 'My people only', icon: Users, on: at.mine, toggle: () => at.setMine(!at.mine) }]} onClear={() => at.setMine(false)} />}
      actions={<>
        <Tip label="New person" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="New person" onClick={() => setAdding(true)}><Icon icon={UserPlus} /></Button></Tip>
        <Menu align="end" trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for people"><Icon icon={Ellipsis} /></Button>} items={[
          { label: 'Take in from a file…', hint: '.vcf', lead: <Icon icon={Upload} size="sm" />, onSelect: () => file.current?.click() },
          { label: 'Save my people as a file', hint: '.vcf', lead: <Icon icon={Download} size="sm" />, disabled: !mine.length, onSelect: () => { const a = document.createElement('a'); a.href = `/api/v1${PATH}-file`; a.download = 'people.vcf'; a.click() } },
        ]} />
      </>}>
      <input ref={file} type="file" accept=".vcf,text/vcard,text/x-vcard" hidden aria-label="A file with people" onChange={(e) => void take(e.target.files?.[0])} />
      {error && !people ? <div className="mail__note"><Signal level="caution" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>The people could not be read. {error}</Signal></div> : !people && <Skeleton rows={7} lead />}
      <List label="People">
        {mine.length > 0 && <Group label="My people">{mine.map(row)}</Group>}
        {others.length > 0 && <Group label="You have mail with"><Some of={others} first={80}>{row}</Some></Group>}
      </List>
      {people?.length === 0 && (at.q.trim() ? <Empty compact icon={SearchX} title="Nobody is called that" />
        : <Empty compact icon={Users} title={at.mine ? 'Nobody in your list yet' : 'Nobody yet'} text="Whoever you have mail with appears here. Keep those who matter, or take them in from the file of another address book." action={<Button size="sm" onClick={() => setAdding(true)}>New person</Button>} />)}
      {adding && <PersonDialog person={{ name: '', address: '' }} onClose={() => setAdding(false)} onKept={(p) => at.show(p.address)} />}
    </Mid>
  )
}

const findMail = (box: Mailbox, p: Person) => box.searchFor(`from:${p.address}`)

/** Who they are, and how their mail is treated. */
export function PersonPage({ box, answers, at }: { box: Mailbox; answers: Answers; at: Shown }) {
  const { data } = useRead<Known[]>(at.address && peoplePath(at.address, false, 20))
  const p = data?.find((x) => x.address === at.address)
  if (!at.address) return <Main><div className="scr__none"><Empty icon={Users} title="People" text="Press somebody in the list to see what is kept about them." /></div></Main>
  if (!p) return <Main title="Person"><div className="scr__none">{data ? <Empty icon={Users} title="Not among your people any more" /> : <Skeleton rows={4} />}</div></Main>
  return (
    <Main title={p.name || p.address} actions={<>
      <Button size="sm" variant="primary" onClick={() => answers.write({ to: `${written(p)}, ` })}><Icon icon={PenLine} size="sm" />Write</Button>
      <Button size="sm" onClick={() => findMail(box, p)}><Icon icon={Mail} size="sm" />Their mail</Button>
      <Button size="sm" variant="ghost" onClick={() => box.ask({ kind: 'person', person: p })}><Icon icon={p.mine ? Pencil : UserPlus} size="sm" />{p.mine ? 'Change' : 'Keep in my people'}</Button>
    </>}>
      <div className="mail__person">
        <div className="mail__person-who"><Face name={p.name || p.address} seed={p.address} size="xl" /><div><b dir="auto">{p.name || p.address}</b><span className="mail__address">{p.address}</span></div></div>
        {p.note && <p className="mail__text">{p.note}</p>}
        <FactList>
          <Fact name="In your list">{p.mine ? 'Yes' : 'No'}</Fact>
          <Fact name="You wrote to them">{p.written ? plural(p.written, 'time') : 'Not from Demido'}</Fact>
          {p.last_at && <Fact name="Last mail" title={longTime(p.last_at)}>{shortTime(p.last_at)}</Fact>}
        </FactList>
        <label className="mail__person-how"><Icon icon={Image} /><span><b>Load the pictures in their mail</b><small>They can then tell that you opened it, and when.</small></span><Switch label="Load the pictures in their mail" checked={p.pictures ?? false} onChange={(pictures) => void treat(p.address, { pictures })} /></label>
        <label className="mail__person-how"><Icon icon={Ban} /><span><b>Block them</b><small>Their mail goes to the spam folder as it comes, and you are not told of it.</small></span><Switch label="Block them" checked={p.blocked ?? false} onChange={(blocked) => void treat(p.address, { blocked })} /></label>
      </div>
    </Main>
  )
}
