/* The list of sessions (DECISIONS S1, S12, S13, S15): those pinned first, then the person's groups, then the rest by when
   they were last used; one search box over it, with the tags to narrow it by behind its button.

   A row says where its session stands (standing.tsx) and the last thing said in it. What a search finds is the core's to
   say, one way for the window and the command line. Titles, tags and groups are searched as you type. What was said is
   searched only when asked, because every message is read for it. */
import { useEffect, useMemo, useState } from 'react'
import { useLocation, useNavigate, useParams } from 'react-router'
import { CalendarClock, Copy, Ellipsis, Folder, FolderMinus, FolderPlus, MessageSquare, Pencil, Pin, PinOff, Plus, SearchX, Sparkles, SquarePen, Tag, Tags, TextSearch, Trash2, X } from 'lucide-react'
import { Button, Dialog, Empty, Glyph, Icon, Menu, Skeleton, Tip, useLiveList, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { dayGroup, longTime, plural, shortTime } from '@/ui/format'
import { Face, Find, Group, List as Items, Place, Row, Some } from '@/ui/list'
import { Side } from '@/ui/screen'
import { useSearched } from '@/ui/searched'
import { pictureOf, useCharacters, type Character } from '@/data/characters'
import { firstModel } from '@/data/model-choices'
import { changeGroup, changeSession, deleteGroup, deleteSession, findSessions, nameOlder, nameSession, newGroup, newSession, stopNamingOlder, useReal, type CoreGroup, type CoreSession, type FoundSession } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { useStanding } from './standing'

export const copy = (text: string) => void copyText(text)

/** A dialog with one line to write: a session's name, a group's. */
function NameDialog({ title, name: was, hint, action, onSave, onClose }: { title: string; name: string; hint?: string; action: string; onSave: (name: string) => Promise<unknown>; onClose: () => void }) {
  const [name, setName] = useState(was)
  const save = async () => { if (name.trim() && name.trim() !== was) await onSave(name.trim()); onClose() }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={title}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!name.trim()} onClick={() => void save()}>{action}</Button></>}>
      <form onSubmit={(e) => { e.preventDefault(); void save() }}>
        <input className="d-input" aria-label="Name" autoFocus placeholder={hint} value={name} onChange={(e) => setName(e.target.value)} onFocus={(e) => e.currentTarget.select()} style={{ width: '100%' }} />
      </form>
    </Dialog>
  )
}

/** A session's new name. */
export function RenameSession({ id, title, onClose }: { id: string; title: string; onClose: () => void }) {
  return <NameDialog title="Rename the session" name={title} action="Rename" onSave={(name) => changeSession(id, { title: name })} onClose={onClose} />
}

/** Every tag in use, the most used first. */
function useTags(): [string, number][] {
  const list = useReal((s) => s.list)
  return useMemo(() => {
    const n = new Map<string, number>()
    for (const s of list ?? []) for (const t of s.tags ?? []) n.set(t, (n.get(t) ?? 0) + 1)
    return [...n].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
  }, [list])
}

/** A session's tags: take one away, write one, or press one in use. */
export function TagsDialog({ session, onClose }: { session: CoreSession; onClose: () => void }) {
  const [tags, setTags] = useState(session.tags ?? [])
  const [typed, setTyped] = useState('')
  const inUse = useTags()
  const add = (text: string) => {
    const more = text.split(',').map((t) => t.trim().replace(/^#/, '').toLowerCase()).filter(Boolean)
    if (more.length) setTags((now) => [...now, ...more.filter((t, i) => !now.includes(t) && more.indexOf(t) === i)].slice(0, 8))
    setTyped('')
  }
  const save = async () => {
    const last = typed.trim().replace(/^#/, '').toLowerCase()
    const all = last && !tags.includes(last) ? [...tags, last] : tags
    if (all.join('\n') !== (session.tags ?? []).join('\n')) await changeSession(session.id, { tags: all })
    onClose()
  }
  const offered = inUse.filter(([t]) => !tags.includes(t) && t.includes(typed.trim().toLowerCase())).slice(0, 12)
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title="Tags" text="A word or two each. Once you change them, a model does not."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" onClick={() => void save()}>Save</Button></>}>
      <form className="sess__tagging" onSubmit={(e) => { e.preventDefault(); if (typed.trim()) add(typed); else void save() }}>
        {tags.length > 0 && <div className="sess__tag-set">
          {tags.map((t) => <span key={t} className="d-badge">{t}<button type="button" className="sess__untag" aria-label={`Take “${t}” away`} onClick={() => setTags(tags.filter((x) => x !== t))}><Icon icon={X} size="sm" /></button></span>)}
        </div>}
        <input className="d-input" aria-label="Add a tag" autoFocus placeholder={tags.length >= 8 ? 'Eight at most' : 'Add a tag, then Enter'} disabled={tags.length >= 8} maxLength={60} value={typed}
          onChange={(e) => (e.target.value.endsWith(',') ? add(e.target.value) : setTyped(e.target.value))}
          onKeyDown={(e) => { if (e.key === 'Backspace' && !typed && tags.length) setTags(tags.slice(0, -1)) }} />
        {offered.length > 0 && tags.length < 8 && <div className="sess__tag-set" role="group" aria-label="Tags in use">
          {offered.map(([t, n]) => <button key={t} type="button" className="d-badge d-badge--outline" title={`${n} session${n === 1 ? '' : 's'}`} onClick={() => add(t)}>{t}</button>)}
        </div>}
      </form>
    </Dialog>
  )
}

/** What a session that is dragged is called, so that only a session is taken where one is dropped. */
const DRAGGED_SESSION = 'application/x-demido-session'
/** The pinned sessions, as a place to drop one. No group has this id. */
const PINNED = 'pinned:'

/** One session: where it stands, its name, the last thing said, when. */
function SessionRow({ s, character, current, menu, children, to }: { s: CoreSession; character?: Character; current: boolean; menu: MenuEntry[]; children?: React.ReactNode; to: string }) {
  const at = useStanding(s.id, s.model, s.last)
  const quiet = !at.busy && !at.tone
  return (
    <div draggable onDragStart={(e) => { e.dataTransfer.setData(DRAGGED_SESSION, s.id); e.dataTransfer.effectAllowed = 'move' }}>
      <Row to={to} current={current} menu={menu} menuLabel={`More for ${s.title}`} title={s.title}
        lead={quiet && character ? <Face size="sm" name={character.name} seed={character.id} picture={pictureOf(character)} /> : <Glyph name={at.sign} busy={at.busy} tone={at.tone} />}
        // Under a session found by what was said in it, what was found says it better.
        sub={(!children || !quiet ? at.said : '') || s.tags?.join(' · ') || undefined}
        end={<time dateTime={new Date(s.updated_at).toISOString()} title={longTime(s.updated_at)}>{shortTime(s.updated_at)}</time>}
        badge={s.schedule_id ? <Icon icon={CalendarClock} size="sm" label="A schedule's session: it runs on its own" /> : undefined} />
      {children}
    </div>
  )
}

export function List() {
  const list = useReal((s) => s.list)
  const groups = useReal((s) => s.groups)
  const naming = useReal((s) => s.naming)
  const { '*': rest } = useParams()
  const current = rest?.split('/')[0]
  const navigate = useNavigate()
  const live = useLiveList()
  const allCharacters = useCharacters((c) => c.list)
  const characters = useMemo(() => new Map((allCharacters ?? []).map((c) => [c.id, c])), [allCharacters])
  const tags = useTags()
  const [renaming, setRenaming] = useState<CoreSession | null>(null)
  const [tagging, setTagging] = useState<CoreSession | null>(null)
  const [deleting, setDeleting] = useState<CoreSession | null>(null)
  // The group being named: a new one (with the session to put in it), or one renamed.
  const [grouping, setGrouping] = useState<{ group?: CoreGroup; session?: string } | null>(null)
  const [over, setOver] = useState<string | null>(null)

  const [typed, setTyped] = useSearched()
  const [inside, setInside] = useState(false)
  // Sent here with words from the search across all of Demido, which looked through what was said too.
  const { search, key } = useLocation()
  useEffect(() => { if (new URLSearchParams(search).has('inside')) setInside(true) }, [search, key])
  const [tag, setTag] = useState<string | null>(null)
  const [found, setFound] = useState<{ typed: string; inside: boolean; all: FoundSession[] } | null>(null)
  const looking = typed.trim()
  // Asked a moment after the typing stops, and again when the sessions change under it.
  useEffect(() => {
    // The next search starts with titles, tags and groups again: inside is slower, and asked for each time.
    if (!looking) { setFound(null); setInside(false); return }
    let wanted = true
    const soon = setTimeout(() => {
      findSessions(looking, inside).then((all) => { if (wanted) setFound({ typed: looking, inside, all }) }, (e: Error) => toast(e.message, undefined, 'task-failed'))
    }, inside ? 250 : 90)
    return () => { wanted = false; clearTimeout(soon) }
  }, [looking, inside, list])
  // A tag that nothing has any more narrows nothing.
  useEffect(() => { if (tag && !tags.some(([t]) => t === tag)) setTag(null) }, [tag, tags])

  const start = async (group?: string) => {
    const id = await newSession(firstModel())
    if (!id) return
    if (group) await changeSession(id, { group })
    navigate(`/sessions/${id}`)
  }
  const byTag = (s: CoreSession) => !tag || (s.tags ?? []).includes(tag)
  const entries = (s: CoreSession): MenuEntry[] => [
    { label: 'Open', lead: <Icon icon={MessageSquare} size="sm" />, onSelect: () => navigate(`/sessions/${s.id}`) },
    { label: s.pinned ? 'Unpin' : 'Pin to the top', lead: <Icon icon={s.pinned ? PinOff : Pin} size="sm" />, onSelect: () => void changeSession(s.id, { pinned: !s.pinned }) },
    { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setRenaming(s) },
    { label: 'Tags…', lead: <Icon icon={Tags} size="sm" />, onSelect: () => setTagging(s) },
    ...(s.messages >= 2 && !s.schedule_id ? [{ label: 'Let a model name it', lead: <Icon icon={Sparkles} size="sm" />, onSelect: () => void nameSession(s.id) }] : []),
    { label: 'Copy the title', lead: <Icon icon={Copy} size="sm" />, onSelect: () => copy(s.title) },
    { kind: 'sep' },
    { kind: 'label', label: 'Group' },
    ...groups.map((g) => ({ label: g.name, lead: <Icon icon={Folder} size="sm" />, checked: s.group_id === g.id, onSelect: () => void changeSession(s.id, { group: s.group_id === g.id ? '' : g.id }) })),
    { label: 'New group…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setGrouping({ session: s.id }) },
    ...(s.group_id ? [{ label: 'Take out of its group', lead: <Icon icon={FolderMinus} size="sm" />, onSelect: () => void changeSession(s.id, { group: '' }) }] : []),
    { kind: 'sep' },
    { label: 'Delete…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(s) },
  ]
  const row = (s: CoreSession, hit?: FoundSession) => (
    <SessionRow key={s.id} s={s} to={`/sessions/${s.id}`} character={characters.get(s.character_id ?? '')} current={s.id === current} menu={entries(s)}>
      {hit && hit.said.length > 0 && (
        <div className="sess__said">
          {hit.said.map((b) => (
            <button key={b.message} type="button" className="sess__bit" onClick={() => navigate(`/sessions/${s.id}`, { state: { at: b.message, hit: b.hit, asked: Date.now() } })}>
              <span className="d-text-tertiary">{b.role === 'user' ? 'You: ' : ''}</span>{b.before}<mark>{b.hit}</mark>{b.after}
            </button>
          ))}
          {hit.messages > hit.said.length && <p className="sess__bits-more">and {plural(hit.messages - hit.said.length, 'more message')}</p>}
        </div>
      )}
    </SessionRow>
  )
  // Where a session can be dropped: a group, none (''), or the pinned ones. One dropped elsewhere is shown there, so it
  // is not pinned any more.
  const onto = (group: string) => ({
    'data-over': over === group ? '' : undefined,
    onDragOver: (e: React.DragEvent) => { if (!e.dataTransfer.types.includes(DRAGGED_SESSION)) return; e.preventDefault(); e.dataTransfer.dropEffect = 'move'; if (over !== group) setOver(group) },
    onDragLeave: (e: React.DragEvent) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(null) },
    onDrop: (e: React.DragEvent) => {
      setOver(null)
      const id = e.dataTransfer.getData(DRAGGED_SESSION)
      if (!id) return
      e.preventDefault()
      const was = list?.find((s) => s.id === id)
      if (group === PINNED) { if (!was?.pinned) void changeSession(id, { pinned: true }); return }
      const change = { ...((was?.group_id ?? '') !== group && { group }), ...(was?.pinned && { pinned: false }) }
      if (Object.keys(change).length) void changeSession(id, change)
    },
  })

  const shown = (list ?? []).filter(byTag)
  const pinned = shown.filter((s) => s.pinned)
  const loose = shown.filter((s) => !s.pinned && (!s.group_id || !groups.some((g) => g.id === s.group_id)))
  const results = looking && found ? found.all.flatMap((f) => { const s = list?.find((x) => x.id === f.session); return s && byTag(s) ? [[s, f] as const] : [] }) : []
  const searched = found && found.typed === looking && found.inside === inside
  const days = Map.groupBy(loose, (s) => dayGroup(s.updated_at))
  const empty = list && !list.length
  return (
    <Side icon={MessageSquare} title="Sessions"
      actions={<>
        {list && list.length > 0 && (
          <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="More for the list"><Icon icon={Ellipsis} /></Button>} items={[
            { label: 'New group…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setGrouping({}) },
            naming.running
              ? { label: 'Stop naming', lead: <Icon icon={X} size="sm" />, hint: `${naming.done} of ${naming.of}`, onSelect: () => void stopNamingOlder() }
              : { label: 'Name and tag the older ones', lead: <Icon icon={Sparkles} size="sm" />, hint: naming.of ? String(naming.of) : 'all done', disabled: !naming.of, onSelect: () => void nameOlder() },
          ]} />
        )}
        <Tip label="New session" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="New session" onClick={() => void start()}><Icon icon={SquarePen} /></Button></Tip>
      </>}
      find={list && list.length > 0 && <Find value={typed} onChange={setTyped} label="Search sessions" busy={Boolean(looking) && !searched} onEnter={() => { if (results.length) navigate(`/sessions/${results[0][0].id}`) }}
        onClear={() => setTag(null)}
        filters={tags.length ? [{ heading: 'Only those with a tag' }, ...tags.slice(0, 60).map(([t]) => ({ id: t, label: t, icon: Tag, on: tag === t, toggle: () => setTag(tag === t ? null : t) }))] : undefined} />}>
      {tag && <p className="sess__only"><span>Only</span><button type="button" className="d-badge" aria-label={`Only those tagged ${tag}. Show everything`} onClick={() => setTag(null)}>{tag}<Icon icon={X} size="sm" /></button></p>}
      {!list && <Skeleton rows={6} lead />}
      {empty && <Empty compact icon={MessageSquare} title="No sessions yet" text="What you ask Demido is kept here." />}
      {looking ? (
        <div aria-live="polite" aria-busy={!searched}>
          {results.length > 0 && <Items label="Found"><Some of={results}>{([s, f]) => row(s, f)}</Some></Items>}
          {searched && !results.length && (
            <Empty compact icon={SearchX} title="Nothing found" text={inside ? 'Titles, tags, groups and what was said were searched.' : 'Titles, tags and groups were searched, not what was said.'}
              action={inside ? undefined : <Button size="sm" onClick={() => setInside(true)}>Search what was said</Button>} />
          )}
          {searched && results.length > 0 && !inside && <Items><Place icon={TextSearch} name="Search what was said too" opens={false} onSelect={() => setInside(true)} /></Items>}
        </div>
      ) : list && list.length > 0 && (
        <Items label="Sessions">
          {pinned.length > 0 && <div className="sess__group" {...onto(PINNED)}><Group label="Pinned"><Some of={pinned} open={(s) => s.id === current}>{(s) => row(s)}</Some></Group></div>}
          {groups.map((g, i) => {
            const all = shown.filter((s) => s.group_id === g.id)
            const its = all.filter((s) => !s.pinned)
            if (tag && !its.length) return null
            const menu: MenuEntry[] = [
              { label: 'New session here', lead: <Icon icon={Plus} size="sm" />, onSelect: () => void start(g.id) },
              { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setGrouping({ group: g }) },
              { kind: 'sep' },
              { label: 'Move up', disabled: i === 0, onSelect: () => void changeGroup(g.id, { position: i }) },
              { label: 'Move down', disabled: i === groups.length - 1, onSelect: () => void changeGroup(g.id, { position: i + 2 }) },
              { kind: 'sep' },
              { label: 'Delete the group', hint: 'keeps its sessions', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => void deleteGroup(g.id) },
            ]
            return (
              <div key={g.id} className="sess__group" {...onto(g.id)}>
                <Group label={g.name} end={its.length} open={g.open} onToggle={() => void changeGroup(g.id, { open: !g.open })} menu={menu}>
                  {its.length ? <Some of={its} open={(s) => s.id === current}>{(s) => row(s)}</Some> : <p className="sess__empty">{all.length ? 'Its sessions are pinned, at the top.' : 'Empty. Drag a session here.'}</p>}
                </Group>
              </div>
            )
          })}
          <div className="sess__group" ref={live} {...onto('')}>
            {[...days].map(([day, its]) => <Group key={day} label={day}><Some of={its} open={(s) => s.id === current}>{(s) => row(s)}</Some></Group>)}
          </div>
        </Items>
      )}
      {renaming && <RenameSession id={renaming.id} title={renaming.title} onClose={() => setRenaming(null)} />}
      {tagging && <TagsDialog session={tagging} onClose={() => setTagging(null)} />}
      {grouping && <NameDialog title={grouping.group ? 'Rename the group' : 'New group'} name={grouping.group?.name ?? ''} hint="For example: Work" action={grouping.group ? 'Rename' : 'Create'} onClose={() => setGrouping(null)}
        onSave={async (name) => {
          if (grouping.group) { await changeGroup(grouping.group.id, { name }); return }
          const made = await newGroup(name)
          if (made && grouping.session) await changeSession(grouping.session, { group: made.id })
        }} />}
      {deleting && <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={`Delete “${deleting.title}”?`} text="Everything said in it goes. Files in its folder stay."
        actions={<><Button onClick={() => setDeleting(null)}>Keep</Button><Button variant="danger" onClick={async () => { const gone = deleting.id; setDeleting(null); await deleteSession(gone); if (gone === current) navigate('/sessions') }}>Delete</Button></>} />}
    </Side>
  )
}
