/* The list of sessions (DECISIONS S1, S12, S13): the person's groups first, then the rest by when they were last
   used; a search over it, and the tags to narrow it by.

   What a search finds is the core's to say, one way for the window and the command line. Titles, tags and groups are
   searched as you type. What was said is searched only when asked, because every message is read for it. */
import { useEffect, useMemo, useState } from 'react'
import { useNavigate, useParams } from 'react-router'
import { CalendarClock, ChevronRight, Copy, Ellipsis, FolderMinus, FolderPlus, MessageSquare, Pencil, Plus, Search, SearchX, Sparkles, Tags, Trash2, X } from 'lucide-react'
import { Button, ContextMenu, Dialog, Empty, Icon, Menu, Skeleton, Switch, Tip, useLiveList, type MenuEntry } from '@/ui'
import { chosenModels, useProviders } from '@/data/providers'
import { useCharacters } from '@/data/characters'
import { firstModel } from '@/data/model-choices'
import { changeGroup, changeSession, deleteGroup, deleteSession, findSessions, nameOlder, nameSession, newGroup, newSession, stopNamingOlder, useReal, type CoreGroup, type CoreSession, type FoundSession } from '@/data/real-sessions'
import { toast } from '@/data/store'

/** How long ago, short: "now", "5 min", "3 h", "2 d". */
function ago(at: number): string {
  const min = Math.max(0, Math.round((Date.now() - at) / 60_000))
  return min < 1 ? 'now' : min < 60 ? `${min} min` : min < 60 * 48 ? `${Math.round(min / 60)} h` : `${Math.round(min / 60 / 24)} d`
}

/** Which part of the list a session sits in, by when it was last used: Today, Yesterday, This week, Earlier. */
function when(at: number): string {
  const day = new Date(); day.setHours(0, 0, 0, 0)
  const start = day.getTime()
  if (at >= start) return 'Today'
  if (at >= start - 86_400_000) return 'Yesterday'
  if (at >= start - 6 * 86_400_000) return 'This week'
  return 'Earlier'
}

export const copy = (text: string) => void navigator.clipboard.writeText(text).then(() => toast('Copied.'), () => toast('Not copied: this browser would not let the page write to the clipboard.', undefined, 'task-failed'))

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
        {tags.length > 0 && <div className="sess__tags">
          {tags.map((t) => <span key={t} className="d-badge">{t}<button type="button" className="sess__untag" aria-label={`Take “${t}” away`} onClick={() => setTags(tags.filter((x) => x !== t))}><Icon icon={X} size="sm" /></button></span>)}
        </div>}
        <input className="d-input" aria-label="Add a tag" autoFocus placeholder={tags.length >= 8 ? 'Eight at most' : 'Add a tag, then Enter'} disabled={tags.length >= 8} maxLength={60} value={typed}
          onChange={(e) => (e.target.value.endsWith(',') ? add(e.target.value) : setTyped(e.target.value))}
          onKeyDown={(e) => { if (e.key === 'Backspace' && !typed && tags.length) setTags(tags.slice(0, -1)) }} />
        {offered.length > 0 && tags.length < 8 && <div className="sess__tags" role="group" aria-label="Tags in use">
          {offered.map(([t, n]) => <button key={t} type="button" className="d-badge d-badge--outline" title={`${n} session${n === 1 ? '' : 's'}`} onClick={() => add(t)}>{t}</button>)}
        </div>}
      </form>
    </Dialog>
  )
}

/** What a session that is dragged is called, so that only a session is taken where one is dropped. */
const DRAGGED_SESSION = 'application/x-demido-session'

export function List() {
  const list = useReal((s) => s.list)
  const groups = useReal((s) => s.groups)
  const naming = useReal((s) => s.naming)
  const { '*': rest } = useParams()
  const current = rest?.split('/')[0]
  const navigate = useNavigate()
  const live = useLiveList()
  const providers = useProviders((p) => p.providers)
  const remote = chosenModels(providers)
  const named = (model: string | null | undefined) => (model ? remote.find((r) => r.id === model)?.name ?? model : '')
  const allCharacters = useCharacters((c) => c.list)
  const characterNames = new Map((allCharacters ?? []).map((c) => [c.id, c.name]))
  const tags = useTags()
  const [renaming, setRenaming] = useState<CoreSession | null>(null)
  const [tagging, setTagging] = useState<CoreSession | null>(null)
  const [deleting, setDeleting] = useState<CoreSession | null>(null)
  // The group being named: a new one (with the session to put in it), or one renamed.
  const [grouping, setGrouping] = useState<{ group?: CoreGroup; session?: string } | null>(null)
  const [over, setOver] = useState<string | null>(null)

  const [typed, setTyped] = useState('')
  const [inside, setInside] = useState(false)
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
    { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => setRenaming(s) },
    { label: 'Tags…', lead: <Icon icon={Tags} size="sm" />, onSelect: () => setTagging(s) },
    ...(s.messages >= 2 && !s.schedule_id ? [{ label: 'Let a model name it', lead: <Icon icon={Sparkles} size="sm" />, onSelect: () => void nameSession(s.id) }] : []),
    { label: 'Copy the title', lead: <Icon icon={Copy} size="sm" />, onSelect: () => copy(s.title) },
    { kind: 'sep' },
    { kind: 'label', label: 'Group' },
    ...groups.map((g) => ({ label: g.name, checked: s.group_id === g.id, onSelect: () => void changeSession(s.id, { group: s.group_id === g.id ? '' : g.id }) })),
    { label: 'New group…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setGrouping({ session: s.id }) },
    ...(s.group_id ? [{ label: 'Take out of its group', lead: <Icon icon={FolderMinus} size="sm" />, onSelect: () => void changeSession(s.id, { group: '' }) }] : []),
    { kind: 'sep' },
    { label: 'Delete…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(s) },
  ]
  const row = (s: CoreSession, hit?: FoundSession) => {
    const menu = entries(s)
    return (
      <li key={s.id}>
        <ContextMenu items={menu}>
          <div className="sess__row" draggable onDragStart={(e) => { e.dataTransfer.setData(DRAGGED_SESSION, s.id); e.dataTransfer.effectAllowed = 'move' }}>
            <button type="button" className="d-row" aria-current={s.id === current ? 'true' : undefined} onClick={() => navigate(`/sessions/${s.id}`)}>
              {s.schedule_id && <span className="d-row__lead"><Icon icon={CalendarClock} size="sm" label="A schedule's session" /></span>}
              <span className="d-row__text"><span className="d-row__title">{s.title}</span><span className="d-row__sub">{[characterNames.get(s.character_id ?? ''), ...(s.tags?.length ? s.tags : [named(s.model)])].filter(Boolean).join(' · ')}</span></span>
              <span className="d-row__meta">{ago(s.updated_at)}</span>
            </button>
            <Menu align="end" trigger={<button type="button" className="sess__more" aria-label={`More for ${s.title}`}><Icon icon={Ellipsis} size="sm" /></button>} items={menu} />
          </div>
        </ContextMenu>
        {hit && hit.said.length > 0 && (
          <div className="sess__said">
            {hit.said.map((b) => (
              <button key={b.message} type="button" className="sess__bit" onClick={() => navigate(`/sessions/${s.id}`, { state: { at: b.message, hit: b.hit, asked: Date.now() } })}>
                <span className="d-text-tertiary">{b.role === 'user' ? 'You: ' : ''}</span>{b.before}<mark>{b.hit}</mark>{b.after}
              </button>
            ))}
            {hit.messages > hit.said.length && <p className="sess__bits-more">and {hit.messages - hit.said.length} more message{hit.messages - hit.said.length === 1 ? '' : 's'}</p>}
          </div>
        )}
      </li>
    )
  }
  const onto = (group: string) => ({
    'data-over': over === group ? '' : undefined,
    onDragOver: (e: React.DragEvent) => { if (!e.dataTransfer.types.includes(DRAGGED_SESSION)) return; e.preventDefault(); e.dataTransfer.dropEffect = 'move'; if (over !== group) setOver(group) },
    onDragLeave: (e: React.DragEvent) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(null) },
    onDrop: (e: React.DragEvent) => {
      setOver(null)
      const id = e.dataTransfer.getData(DRAGGED_SESSION)
      if (!id) return
      e.preventDefault()
      if ((list?.find((s) => s.id === id)?.group_id ?? '') !== group) void changeSession(id, { group })
    },
  })

  const shown = (list ?? []).filter(byTag)
  const loose = shown.filter((s) => !s.group_id || !groups.some((g) => g.id === s.group_id))
  const results = looking && found ? found.all.flatMap((f) => { const s = list?.find((x) => x.id === f.session); return s && byTag(s) ? [[s, f] as const] : [] }) : []
  // A tag that only one session has narrows the list to what a look at it shows: those are behind the dots.
  const chips = tags.filter(([, n]) => n > 1).slice(0, 7)
  return (
    <aside className="app-side" aria-label="Sessions">
      <div className="app-side__head">
        <span className="d-type-headline">Sessions</span>
        <span className="app-spacer" />
        {list && list.length > 0 && (
          <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="More for the list"><Icon icon={Ellipsis} /></Button>} items={[
            { label: 'New group…', lead: <Icon icon={FolderPlus} size="sm" />, onSelect: () => setGrouping({}) },
            naming.running
              ? { label: 'Stop naming', lead: <Icon icon={X} size="sm" />, hint: `${naming.done} of ${naming.of}`, onSelect: () => void stopNamingOlder() }
              : { label: 'Name and tag the older ones', lead: <Icon icon={Sparkles} size="sm" />, hint: naming.of ? String(naming.of) : 'all done', disabled: !naming.of, onSelect: () => void nameOlder() },
          ]} />
        )}
        <Tip label="New session"><Button size="sm" variant="ghost" iconOnly aria-label="New session" onClick={() => void start()}><Icon icon={Plus} /></Button></Tip>
      </div>
      {list && list.length > 0 && <>
        <div className="d-input-wrap">
          <Icon icon={Search} />
          <input className="d-input" type="search" placeholder="Search" aria-label="Search the sessions" value={typed} onChange={(e) => setTyped(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape' && typed) { e.preventDefault(); e.stopPropagation(); setTyped('') }
              if (e.key === 'Enter' && results.length) navigate(`/sessions/${results[0][0].id}`)
            }} />
          {typed && <Button variant="ghost" size="sm" iconOnly aria-label="Clear the search" onClick={() => setTyped('')}><Icon icon={X} size="sm" /></Button>}
        </div>
        {looking && (
          <label className="d-check sess__inside">
            <Switch checked={inside} onChange={setInside} label="Search inside the sessions" />
            <span className="d-check__text">Search inside<small>Slower. Keep it off unless you need it.</small></span>
          </label>
        )}
        {tags.length > 0 && (
          <div className="sess__tags sess__filter" role="group" aria-label="Only those with a tag">
            {(tag && !chips.some(([t]) => t === tag) ? [[tag, 0] as [string, number], ...chips] : chips).map(([t, n]) => (
              <button key={t} type="button" className={tag === t ? 'd-badge' : 'd-badge d-badge--outline'} aria-pressed={tag === t} title={n ? `${n} session${n === 1 ? '' : 's'}` : undefined} onClick={() => setTag(tag === t ? null : t)}>{t}</button>
            ))}
            {tags.length > chips.length && (
              <Menu align="start" trigger={<button type="button" className="d-badge d-badge--outline" aria-label={chips.length ? 'More tags' : 'Tags'}>{chips.length ? <Icon icon={Ellipsis} size="sm" /> : <><Icon icon={Tags} size="sm" />Tags</>}</button>}
                items={tags.slice(0, 60).map(([t, n]) => ({ label: t, hint: String(n), checked: tag === t, onSelect: () => setTag(tag === t ? null : t) }))} />
            )}
          </div>
        )}
      </>}
      <div className="app-side__scroll">
        {!list && <Skeleton rows={5} />}
        {list && !list.length && <Empty icon={MessageSquare} title="No sessions yet" />}
        {looking ? (
          <div aria-live="polite" aria-busy={found?.typed !== looking || found.inside !== inside}>
            {results.length > 0 && <ul className="d-list">{results.map(([s, f]) => row(s, f))}</ul>}
            {found && found.typed === looking && found.inside === inside && !results.length && (
              <Empty icon={SearchX} title="Nothing found" text={inside ? undefined : 'Titles, tags and groups were searched, not what was said.'}
                action={inside ? undefined : <Button size="sm" onClick={() => setInside(true)}>Search inside</Button>} />
            )}
          </div>
        ) : <>
          {groups.map((g, i) => {
            const its = shown.filter((s) => s.group_id === g.id)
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
                <ContextMenu items={menu}>
                  <div className="sess__group-head">
                    <button type="button" className="sess__group-toggle" aria-expanded={g.open} onClick={() => void changeGroup(g.id, { open: !g.open })}>
                      <Icon icon={ChevronRight} size="sm" /><span>{g.name}</span><span className="d-text-tertiary">{its.length}</span>
                    </button>
                    <Menu align="end" trigger={<button type="button" className="sess__more" aria-label={`More for the group ${g.name}`}><Icon icon={Ellipsis} size="sm" /></button>} items={menu} />
                  </div>
                </ContextMenu>
                {g.open && (its.length ? <ul className="d-list">{its.map((s) => row(s))}</ul> : <p className="sess__empty">Empty. Drag a session here.</p>)}
              </div>
            )
          })}
          <div className="sess__loose" {...onto('')}>
            <ul className="d-list" ref={live}>
              {loose.flatMap((s, i) => [
                ...(i === 0 || when(loose[i - 1].updated_at) !== when(s.updated_at) ? [<li key={`when-${when(s.updated_at)}`} className="d-list__label">{when(s.updated_at)}</li>] : []),
                row(s),
              ])}
            </ul>
          </div>
        </>}
      </div>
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
    </aside>
  )
}
