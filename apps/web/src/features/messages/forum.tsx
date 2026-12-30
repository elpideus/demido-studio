/* A Discord forum, and the threads of a channel (DECISIONS G64): each post with its title, how it begins, its tags, how much
   was answered and when, as Discord's app lists them; found by name and by tags, all of them however old, 25 at a time.
   A post opens as a chat of its own. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { ImageIcon, Lock, MessageCircle, MessagesSquare, Pin, Plus, Search } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { draftOf, dropDraft, useDraft } from '@/data/drafts'
import { Button, Dialog, Empty, Glyph, Icon, Signal, Skeleton } from '@/ui'
import { ago, count, longTime, shortCount } from '@/ui/format'
import { lost } from './outbox'
import { chatPath, type Chat, type Line, type Tag } from './chat'
import { OwnEmoji, plainWords } from './words'
import './forum.css'

export interface Post { id: string; name: string; by?: string | null; by_name?: string | null; began?: number | null; last?: number | null; count?: number | null; tags?: string[]; first?: Line | null; over?: boolean; closed?: boolean; pinned?: boolean; joined?: boolean }
interface Page { posts: Post[]; more: boolean; total?: number | null }

/** A tag's own sign: an emoji, or one of the server's. */
const TagSign = ({ tag }: { tag: Tag }) => {
  const own = /^<(a?):(\w+):(\d+)>$/.exec(tag.emoji ?? '')
  return own ? <OwnEmoji id={own[3]!} name={own[2]!} moving={own[1] === 'a'} /> : tag.emoji ? <span aria-hidden="true">{tag.emoji}</span> : null
}

/** `threads`: those of a channel for talking, which have no tags. */
export function Posts({ account, chat, threads = false, nameFor, onOpen, onNew }: { account: string; chat: Chat; threads?: boolean; nameFor: (id?: string | null) => string; onOpen: (id: string) => void; onNew?: () => void }) {
  const [q, setQ] = useState('')
  const [tags, setTags] = useState<string[]>([])
  const [posts, setPosts] = useState<Post[] | null>(null)
  const [more, setMore] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const asked = useRef(0)
  const all = chat.extra?.tags ?? []
  const what = threads ? 'thread' : 'post'

  const read = async (from: number) => {
    const n = ++asked.current
    setBusy(true); setProblem(null)
    try {
      const page = await coreGet<Page>(`${chatPath(account, chat.id)}/posts?${new URLSearchParams({ offset: String(from), ...(q.trim() ? { q: q.trim() } : {}), ...(tags.length ? { tags: tags.join(',') } : {}) })}`)
      if (n !== asked.current) return
      setPosts((was) => (from && was ? [...was, ...page.posts.filter((p) => !was.some((x) => x.id === p.id))] : page.posts))
      setMore(page.more)
    } catch (e) { if (n === asked.current) setProblem((e as Error).message) }
    if (n === asked.current) setBusy(false)
  }
  // Asked once the person stops typing: Discord counts how often it is asked.
  useEffect(() => {
    const t = window.setTimeout(() => void read(0), q.trim() ? 450 : 0)
    return () => { window.clearTimeout(t); asked.current++ }
  }, [chat.id, q, tags.join()])

  const finding = Boolean(q.trim() || tags.length)
  return (
    <div className="forum">
      <div className="forum__head">
        <span className="d-find" role="search">
          <Icon icon={Search} size="sm" />
          <input type="search" aria-label={`Search the ${what}s`} placeholder={`Search the ${what}s`} value={q} spellCheck={false} autoComplete="off" onChange={(e) => setQ(e.target.value)} />
          {busy && posts && <Glyph name="task-running" busy />}
        </span>
        {onNew && <Button size="sm" variant="primary" onClick={onNew}><Icon icon={Plus} size="sm" />New {what}</Button>}
      </div>
      {all.length > 0 && (
        <div className="forum__tags" role="group" aria-label="Only posts with these tags">
          {all.map((t) => <button key={t.id} type="button" className="chats__chip" aria-pressed={tags.includes(t.id)} onClick={() => setTags((was) => (was.includes(t.id) ? was.filter((x) => x !== t.id) : [...was, t.id]))}><TagSign tag={t} />{t.name}</button>)}
        </div>
      )}
      {problem && <Signal level="caution" actions={<Button size="sm" onClick={() => void read(0)}>Try again</Button>}>The {what}s were not read. {problem}</Signal>}
      {!posts && !problem && <Skeleton rows={6} />}
      {posts?.length === 0 && !problem && (finding ? <p className="app-empty">No {what} is like that.</p> : <Empty compact icon={MessagesSquare} title={`No ${what}s yet`} text={onNew ? 'Yours is the first.' : 'None was begun here.'} />)}
      {posts && posts.length > 0 && (
        <ul className="forum__posts">
          {posts.map((p) => <PostRow key={p.id} post={p} tags={all} nameFor={nameFor} onOpen={() => onOpen(p.id)} />)}
        </ul>
      )}
      {more && posts && <Button size="sm" variant="ghost" disabled={busy} onClick={() => void read(posts.length)}>{busy ? 'Reading…' : 'Show more'}</Button>}
    </div>
  )
}

function PostRow({ post: p, tags, nameFor, onOpen }: { post: Post; tags: Tag[]; nameFor: (id?: string | null) => string; onOpen: () => void }) {
  const by = p.by_name || (p.by ? nameFor(p.by) : '')
  const begins = p.first ? plainWords(p.first.text, 'discord', nameFor) : ''
  const its = (p.tags ?? []).map((id) => tags.find((t) => t.id === id)).filter((t): t is Tag => Boolean(t))
  const last = p.last ?? p.began
  const facts: ReactNode[] = [
    p.count != null && <span key="n"><Icon icon={MessageCircle} size="sm" label="Messages" />{shortCount(p.count)}</span>,
    last && <time key="t" title={longTime(last)}>{ago(last)}</time>,
    p.joined && <span key="j">Followed</span>,
  ]
  return (
    <li>
      <button type="button" className="forum__post" onClick={onOpen}>
        {its.length > 0 && <span className="forum__on">{its.map((t) => <span key={t.id} className="d-badge d-badge--outline"><TagSign tag={t} />{t.name}</span>)}</span>}
        <span className="forum__name" dir="auto">{p.pinned && <Icon icon={Pin} size="sm" label="Pinned" />}{p.closed && <Icon icon={Lock} size="sm" label="Closed" />}{p.name}</span>
        {(by || begins || p.first?.media) && <span className="forum__first" dir="auto">{by && <strong>{by}: </strong>}{begins || (p.first?.media ? <><Icon icon={ImageIcon} size="sm" /> {p.first.media.name ?? 'A picture'}</> : '')}</span>}
        <span className="forum__facts">{facts.filter(Boolean)}</span>
      </button>
    </li>
  )
}

/** A new post in a forum: its title, its first message, its tags. Or a new thread in a channel, by its name alone. */
export function NewPostDialog({ account, chat, thread, on, onMade, onClose }: { account: string; chat: Chat; thread?: boolean; /** The message a thread is begun on. */ on?: Line; onMade: (id: string) => void; onClose: () => void }) {
  // Kept while it is written, also when this window is shut: a long post is not lost by a wrong key.
  const key = `post/${account}/${chat.id}`
  const [name, setName] = useDraft(`${key}/name`, '')
  const [text, setText] = useDraft(`${key}/text`, '')
  const [tags, setTags] = useState<string[]>([])
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [title, setTitle] = useState(() => (on ? on.text.replace(/\s+/g, ' ').trim().slice(0, 40) : ''))
  const all = (chat.extra?.tags ?? []).filter((t) => !t.guarded)
  const ready = thread ? title.trim() : name.trim() && text.trim()
  const make = async () => {
    setBusy(true); setProblem(null)
    try {
      const made = thread ? await coreSend<Chat>('POST', `${chatPath(account, chat.id)}/threads`, { name: title.trim(), on: on?.id })
        : await coreSend<Chat>('POST', `${chatPath(account, chat.id)}/posts`, { name: draftOf(`${key}/name`, '').trim(), text: draftOf(`${key}/text`, '').trim(), tags, mentions: [] })
      if (!thread) { dropDraft(`${key}/name`); dropDraft(`${key}/text`) }
      onMade(made.id)
      onClose()
    } catch (e) { setProblem(lost(e) ? 'It is not known whether it was made. Look in the list before you make it again.' : (e as Error).message) }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={thread ? 'New thread' : `New post in ${chat.name.replace(/^#/, '')}`} text={thread ? (on ? 'It begins at the message you chose. Everyone in the channel sees it.' : 'A talk of its own beside the channel. Everyone in the channel sees it.') : undefined}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ready} onClick={() => void make()}>{busy ? 'Making it…' : thread ? 'Make the thread' : 'Post it'}</Button></>}>
      {thread ? <label className="d-field"><span className="d-field__label">Its name</span><input className="d-input" autoFocus value={title} maxLength={100} onChange={(e) => setTitle(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing && ready && !busy) { e.preventDefault(); void make() } }} /></label> : (
        <>
          <label className="d-field"><span className="d-field__label">Title</span><input className="d-input" autoFocus value={name} maxLength={100} onChange={(e) => setName(e.target.value)} /></label>
          <label className="d-field"><span className="d-field__label">What it says</span><textarea className="d-input" rows={6} value={text} maxLength={2000} onChange={(e) => setText(e.target.value)} /></label>
          {all.length > 0 && (
            <div className="d-field"><span className="d-field__label">Tags{tags.length > 0 && ` · ${count(tags.length)} of 5`}</span>
              <div className="forum__tags" role="group" aria-label="Tags">
                {all.map((t) => <button key={t.id} type="button" className="chats__chip" aria-pressed={tags.includes(t.id)} disabled={!tags.includes(t.id) && tags.length >= 5} onClick={() => setTags((was) => (was.includes(t.id) ? was.filter((x) => x !== t.id) : [...was, t.id]))}><TagSign tag={t} />{t.name}</button>)}
              </div>
            </div>
          )}
        </>
      )}
      {problem && <Signal level="caution">{problem}</Signal>}
    </Dialog>
  )
}
