/* Stories (Telegram) and status (WhatsApp), as their own apps show them (DECISIONS G31): the people who posted
   in the last day in place of the chats, a ring around those not yet seen; opened, each fills the window, one
   after the other, five seconds a photo and a video its own length, with a line to answer it. The person's own
   are first: posted as words on a colour (WhatsApp) or a photo or a video with a caption, for the audience the
   person chooses, and taken back; who saw each, and who reacted (G41). Seeing one tells its poster only where the
   account sends read receipts. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { ChevronLeft, ChevronRight, Clock, Eye, ImagePlus, Pause, Play, Plus, Search, SendHorizontal, Trash2, Type, Users, X } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { draftOf, dropDraft, useDraft } from '@/data/drafts'
import { toast } from '@/data/toasts'
import { Button, Dialog, Glyph, Icon, Segmented, Select } from '@/ui'
import { ago } from '@/ui/format'
import { inField, useKeysHere } from '@/ui/keys'
import { Group, Row } from '@/ui/list'
import { facts, keyFor, keyUsed } from './box'
import { api, type Media } from './carried'
import { prepare, type Pending } from './files'
import { fileOf } from './kept-files'
import { letGo, lost, sendOut, type Unsent } from './outbox'
import { Words, type Entity } from './words'
import './dialogs.css'
import './stories.css'

export interface Story { who: string; who_name: string; id: string; at: number; expires: number; text: string; media: Media | null; extra: { background?: number; font?: number; entities?: Entity[]; views?: number; reactions?: number; viewers?: unknown[]; audience?: { kind: string; people: number } } | null; seen: boolean; mine: boolean; file: boolean }
export interface Poster { who: string; name: string; mine: boolean; stories: Story[]; unseen: boolean }

const base = (id: string) => `/linked/${encodeURIComponent(id)}`
const storyFile = (account: string, s: Story) => api(`${base(account)}/stories/${encodeURIComponent(s.who)}/${encodeURIComponent(s.id)}/file`)
const colour = (argb?: number) => (argb == null ? '#1e6e4f' : `#${(argb & 0xffffff).toString(16).padStart(6, '0')}`)
// WhatsApp's fonts for a text status, as near as the window's own come.
const FONTS: Record<number, { family: string; weight?: number; label: string }> = {
  0: { family: 'system-ui, sans-serif', label: 'Sans' },
  1: { family: 'Georgia, serif', label: 'Serif' },
  2: { family: '"Segoe Script", "Brush Script MT", cursive', label: 'Script' },
  6: { family: 'system-ui, sans-serif', weight: 800, label: 'Bold' },
  10: { family: '"Courier New", monospace', weight: 700, label: 'Typewriter' },
}
const BACKGROUNDS = [0xff1e6e4f, 0xff005c4b, 0xff7e57c2, 0xffc2185b, 0xff5d4037, 0xff283593, 0xffef6c00, 0xff37474f]
/** Who a story is for, as the services' apps say it. */
const AUDIENCES: Record<string, string> = { everyone: 'Everyone', contacts: 'My contacts', close: 'Close friends', only: 'Only share with…', except: 'My contacts except…' }
const audienceSaid = (a?: { kind: string; people: number }) =>
  !a ? null : a.kind === 'only' ? `Only ${a.people} ${a.people === 1 ? 'person' : 'people'}` : a.kind === 'except' ? `My contacts except ${a.people}` : AUDIENCES[a.kind]
interface View { who: string; name?: string | null; at: number; reaction?: string | null }

/** Stories grouped by who posted them: the person's own first, then those not yet seen, the newest first. */
export function posters(stories: Story[]): Poster[] {
  const by = new Map<string, Poster>()
  for (const s of stories) {
    const p = by.get(s.who) ?? { who: s.who, name: s.mine ? 'You' : s.who_name || s.who.split('@')[0], mine: s.mine, stories: [], unseen: false }
    p.stories.push(s)
    p.unseen ||= !s.seen && !s.mine
    by.set(s.who, p)
  }
  const all = [...by.values()]
  for (const p of all) p.stories.sort((a, b) => a.at - b.at)
  const newest = (p: Poster) => p.stories[p.stories.length - 1]?.at ?? 0
  return all.sort((a, b) => Number(b.mine) - Number(a.mine) || Number(b.unseen) - Number(a.unseen) || newest(b) - newest(a))
}

/** Everybody's stories, in place of the chats: the person's own first, then what is new. `posting`: one of the person's own
    is on its way. */
export function StoryList({ people, find, posting, picture, onOpen, onNew, service }: { people: Poster[]; /** Only those whose name holds this. */ find: string; posting: boolean; picture: (who: string, name: string) => ReactNode; onOpen: (who: string) => void; onNew: () => void; service: string }) {
  const telegram = service === 'telegram'
  const mine = people.find((p) => p.mine)
  const named = people.filter((p) => !p.mine && p.name.toLocaleLowerCase().includes(find))
  const fresh = named.filter((p) => p.unseen), seen = named.filter((p) => !p.unseen)
  const row = (p: Poster) => {
    const last = p.stories[p.stories.length - 1]!
    return <Row key={p.who} name={p.name} title={p.name} lead={<span className="sty__ring" data-seen={p.unseen ? undefined : ''}>{picture(p.who, p.name)}</span>} sub={`${ago(last.at)}${p.stories.length > 1 ? ` · ${p.stories.length} of them` : ''}`} strong={p.unseen} opens={false} onSelect={() => onOpen(p.who)} />
  }
  return (
    <>
      {mine && <Row name="You" title={telegram ? 'Your story' : 'Your status'} lead={<span className="sty__ring" data-seen="">{picture(mine.who, 'You')}</span>} sub={posting ? 'Posting…' : `${ago(mine.stories[mine.stories.length - 1]!.at)} · see who looked`} opens={false} onSelect={() => onOpen(mine.who)} />}
      <Row name={telegram ? 'Add story' : 'Add status'} title={mine ? 'Post another' : telegram ? 'Add story' : 'Add status'} lead={<span className="sty__add"><Icon icon={posting ? Clock : Plus} /></span>} sub={posting && !mine ? 'Posting…' : telegram ? 'A photo or a video, for a day' : 'Words, a photo or a video, for a day'} opens={false} onSelect={onNew} />
      {fresh.length > 0 && <Group label="New">{fresh.map(row)}</Group>}
      {seen.length > 0 && <Group label="Seen">{seen.map(row)}</Group>}
      {!fresh.length && !seen.length && <p className="app-empty">{find ? 'Nobody of that name has one.' : telegram ? 'No new stories from your contacts.' : 'No status updates from your contacts in the last day.'}</p>}
    </>
  )
}

/** One person's stories after another, the whole window. */
export function StoryViewer({ account, service, people, start, onClose, onChanged }: { account: string; service: string; people: Poster[]; start: string; onClose: () => void; onChanged: () => void }) {
  // One after another in the order they were in when this was opened: each one looked at moves down the list, and by its
  // place there the next person's would be shown in its stead, and be told that it was seen.
  const [order] = useState(() => people.map((p) => p.who))
  const all = order.flatMap((of) => people.find((p) => p.who === of) ?? [])
  const [who, setWho] = useState(start)
  const pi = all.findIndex((p) => p.who === who)
  const p = all[pi]
  const [si, setSi] = useState(() => { const i = p?.stories.findIndex((s) => !s.seen) ?? 0; return i < 0 ? 0 : i })
  const [held, setPaused] = useState(false)
  const [progress, setProgress] = useState(0)
  const [views, setViews] = useState<{ count: number; views: View[] } | null | 'open'>(null)
  const video = useRef<HTMLVideoElement>(null)
  const s = p?.stories[si]
  /** What became of the picture or video, by the story it is in: until it is there, nothing of the story was seen. */
  const [came, setCame] = useState<{ of: string; as: 'there' | 'failed'; } | null>(null)
  const [tries, setTries] = useState(0)
  const media = !s?.media || (came?.of === s.id && came.as === 'there') ? 'there' : came?.of === s.id ? 'failed' : 'coming'
  const now = useRef(s?.id)
  now.current = s?.id
  // An answer is typed to one person's one story, and kept under it.
  const place = `story/${account}/${s?.who}/${s?.id}`
  const [reply, setReply] = useDraft(place, '')
  /** The answer that is on its way, or did not go: its words stay in the box until it went. */
  const [answering, setAnswering] = useState<{ place: string; problem: string | null } | null>(null)
  const sending = answering?.place === place && answering.problem === null
  const problem = answering?.place === place ? answering.problem : null
  // The next story does not come while the person is at this one.
  const paused = held || sending || problem !== null || media !== 'there'
  const next = () => {
    if (!p) return
    if (si + 1 < p.stories.length) setSi(si + 1)
    else if (pi + 1 < all.length) { setWho(all[pi + 1]!.who); setSi(0) }
    else onClose()
  }
  const back = () => {
    if (si > 0) setSi(si - 1)
    else if (pi > 0) { setWho(all[pi - 1]!.who); setSi(Math.max(0, all[pi - 1]!.stories.length - 1)) }
  }
  // Seen once shown; a photo or words for five seconds, a video its own length.
  useEffect(() => {
    if (!s) return
    setProgress(0)
    setViews(null)
  }, [s?.who, s?.id])
  useEffect(() => {
    if (s && media === 'there' && !s.seen && !s.mine) void coreSend('POST', `${base(account)}/stories/${encodeURIComponent(s.who)}/${encodeURIComponent(s.id)}/seen`).then(onChanged, () => {})
  }, [s?.who, s?.id, media])
  useEffect(() => {
    if (!s || paused || s.media?.kind === 'video') return
    const t = window.setInterval(() => setProgress((v) => { if (v >= 1) { window.clearInterval(t); next(); return 1 } return v + 0.02 }), 100)
    return () => window.clearInterval(t)
  }, [s?.id, paused, who])
  // Gone while it was looked at (taken away on the phone, or its day over): nothing is left to show.
  const gone = !s
  useEffect(() => { if (gone) onClose() }, [gone])
  const whole = useRef<HTMLDivElement>(null)
  useKeysHere(whole, Boolean(p && s), (e) => {
    if (inField(e)) return
    if (e.key === 'Escape') { e.preventDefault(); if (views) { setViews(null); setPaused(false) } else onClose() }
    // With Ctrl and Alt the arrows are the desktop's: they put this window somewhere.
    else if (e.ctrlKey || e.metaKey || e.altKey) return
    else if (e.key === 'ArrowRight') next()
    else if (e.key === 'ArrowLeft') back()
    else if (e.key === ' ') { e.preventDefault(); setPaused((v) => !v) }
  })
  useEffect(() => { const v = video.current; if (v) { if (paused) v.pause(); else void v.play().catch(() => {}) } }, [paused])
  if (!p || !s) return null
  const send = async () => {
    const typed = draftOf(place, '')
    const text = typed.trim()
    if (!text || sending) return
    const name = place.replace('story/', 'story-key/')
    const key = keyFor(name, text)
    setAnswering({ place, problem: null })
    try {
      await coreSend('POST', `${base(account)}/stories/${encodeURIComponent(s.who)}/${encodeURIComponent(s.id)}/reply`, { text, key })
      keyUsed(name)
      if (draftOf(place, '') === typed) dropDraft(place)
      setAnswering((was) => (was?.place === place ? null : was))
      toast(`Sent to ${p.name}.`)
    } catch (e) {
      const why = lost(e) ? `It is not known whether this arrived. Look in ${service} before you send it again.` : `Not sent. ${(e as Error).message}`
      if (now.current === s.id) setAnswering({ place, problem: why })
      // Another story is shown by now, or none: its words are kept under it.
      else toast(`${why} Your words are kept under the story.`, undefined, 'task-failed')
    }
  }
  const showViews = async () => {
    setPaused(true); setViews('open')
    // Another story may be on the screen by the time it comes: these are not that one's.
    const still = () => now.current === s.id
    try {
      const seen = await coreGet<{ count: number; views: View[] }>(`${base(account)}/stories/${encodeURIComponent(s.id)}/viewers`)
      if (still()) setViews(seen)
    } catch (e) {
      if (!still()) return
      toast(`Not read. ${(e as Error).message}`, undefined, 'task-failed'); setViews(null); setPaused(false)
    }
  }
  const seenCount = s.extra?.views ?? s.extra?.viewers?.length ?? 0
  const remove = async () => {
    try { await coreSend('DELETE', `${base(account)}/stories/${encodeURIComponent(s.id)}`); onChanged(); if (p.stories.length === 1) onClose(); else if (si + 1 === p.stories.length) next() } catch (e) { toast(`Not taken away. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const font = FONTS[s.extra?.font ?? 0] ?? FONTS[0]
  const arrives = { onLoad: () => setCame({ of: s.id, as: 'there' }), onError: () => setCame({ of: s.id, as: 'failed' }) }
  return (
    <div className="sty__view" ref={whole} role="dialog" aria-label={`${p.name}'s ${s.media ? 'story' : 'status'}`}>
      <div className="sty__stage" onPointerDown={() => setPaused(true)} onPointerUp={() => setPaused(false)}>
        <div className="sty__bars">{p.stories.map((x, i) => <span key={x.id}><span style={{ width: `${i < si ? 100 : i === si ? Math.min(100, progress * 100) : 0}%` }} /></span>)}</div>
        <div className="sty__head" onPointerDown={(e) => e.stopPropagation()}>
          <span className="sty__head-who"><strong>{p.name}</strong><span>{ago(s.at)}</span></span>
          <Button size="sm" variant="ghost" iconOnly aria-label={held ? 'Play' : 'Pause'} onClick={() => setPaused(!held)}><Icon icon={held ? Play : Pause} /></Button>
          {s.mine && <Button size="sm" variant="ghost" iconOnly aria-label="Take it away" onClick={() => void remove()}><Icon icon={Trash2} /></Button>}
          <Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} /></Button>
        </div>
        {s.media?.kind === 'video' ? (
          <video ref={video} key={`${s.id} ${tries}`} className="sty__media" src={storyFile(account, s)} autoPlay playsInline {...arrives} onLoadedData={arrives.onLoad} onEnded={next} onTimeUpdate={(e) => setProgress(e.currentTarget.currentTime / (e.currentTarget.duration || 1))} />
        ) : s.media ? (
          <img key={`${s.id} ${tries}`} className="sty__media" src={storyFile(account, s)} alt="" {...arrives} />
        ) : (
          <div className="sty__text" style={{ background: colour(s.extra?.background), fontFamily: font.family, fontWeight: font.weight }}><span>{s.text}</span></div>
        )}
        {media === 'coming' && <p className="sty__wait"><Glyph name="task-running" busy /> Fetching it…</p>}
        {media === 'failed' && <div className="sty__wait" role="alert" onPointerDown={(e) => e.stopPropagation()}><p>The {s.media!.kind === 'video' ? 'video' : 'picture'} could not be fetched.</p><Button size="sm" onClick={() => { setCame(null); setTries((n) => n + 1) }}>Try again</Button></div>}
        {s.media && s.text && <p className="sty__caption"><Words text={s.text} entities={s.extra?.entities} service={s.extra?.entities ? 'telegram' : 'whatsapp'} /></p>}
        <button type="button" className="sty__nav sty__nav--back" aria-label="Back" onPointerDown={(e) => e.stopPropagation()} onClick={back}><Icon icon={ChevronLeft} /></button>
        <button type="button" className="sty__nav sty__nav--next" aria-label="Next" onPointerDown={(e) => e.stopPropagation()} onClick={next}><Icon icon={ChevronRight} /></button>
        {s.mine && (
          <div className="sty__mine" onPointerDown={(e) => e.stopPropagation()}>
            <Button size="sm" variant="ghost" onClick={() => void showViews()}><Icon icon={Eye} size="sm" />{seenCount ? `Seen by ${seenCount}` : 'No views yet'}</Button>
            {audienceSaid(s.extra?.audience) && <span className="sty__audience"><Icon icon={Users} size="sm" />{audienceSaid(s.extra?.audience)}</span>}
          </div>
        )}
        {s.mine && views && (
          <div className="sty__views" role="dialog" aria-label="Who saw it" onPointerDown={(e) => e.stopPropagation()}>
            <div className="sty__views-head"><strong>{views === 'open' ? 'Who saw it' : `Seen by ${views.count}`}</strong><Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={() => { setViews(null); setPaused(false) }}><Icon icon={X} /></Button></div>
            {views === 'open' ? <p className="app-empty"><Glyph name="task-running" busy /> Reading…</p> : (
              <ul className="sty__views-list">
                {views.views.map((v) => <li key={v.who}><span className="sty__views-who">{v.name || 'Someone not in your contacts'}</span><span className="sty__views-at">{v.reaction && <span className="sty__views-reaction">{v.reaction}</span>}{ago(v.at)}</span></li>)}
                {!views.views.length && <li className="app-empty">No one has seen it yet.</li>}
              </ul>
            )}
          </div>
        )}
        {!s.mine && (
          <form className="sty__reply" onPointerDown={(e) => e.stopPropagation()} onSubmit={(e) => { e.preventDefault(); void send() }}>
            {problem && <p className="sty__problem" role="alert">{problem}</p>}
            <input className="d-input" placeholder={`Answer ${p.name}`} aria-label={`Answer ${p.name}`} value={reply} readOnly={sending} onFocus={() => setPaused(true)} onBlur={() => setPaused(false)} onChange={(e) => { setReply(e.target.value); if (problem) setAnswering(null) }} />
            <Button variant="primary" size="sm" iconOnly={!problem} type="submit" aria-label={sending ? 'Being sent' : problem ? undefined : 'Send'} disabled={!reply.trim() || sending}><Icon icon={sending ? Clock : SendHorizontal} />{problem && 'Try again'}</Button>
          </form>
        )}
      </div>
    </div>
  )
}

/** A story or a status to post: words on a colour (WhatsApp), or a photo or a video with a caption. It closes as it is
    posted: until it is there, the person's own ring says so. `again`: one that was not posted, to be changed. */
export function StoryComposer({ account, service, again, onClose }: { account: string; service: string; again?: Unsent | null; onClose: () => void }) {
  const whatsapp = service === 'whatsapp'
  const was = again?.body as { background?: number; font?: number; audience?: string; people?: string[] } | undefined
  const [kind, setKind] = useState<'text' | 'media'>(again ? (again.file ? 'media' : 'text') : whatsapp ? 'text' : 'media')
  // Kept while it is written; one that comes back is kept as what was not posted, until it is.
  const [draft, setDraft] = useDraft(`story/${account}/new`, '')
  const [own, setOwn] = useState(again?.look.text ?? '')
  const [text, setText] = again ? [own, setOwn] : [draft, setDraft]
  const [background, setBackground] = useState(was?.background ?? BACKGROUNDS[0])
  const [font, setFont] = useState(was?.font ?? 0)
  const [file, setFile] = useState<Pending | null>(null)
  useEffect(() => { if (again?.file) void fileOf(again.key).then((f) => f && prepare(f)).then((p) => { if (p) setFile((now) => now ?? p) }) }, [])
  // Who it is for: the last choice, for this account (G41).
  const remembered = `demido.story-audience.${account}`
  const choices = whatsapp ? ['contacts', 'except', 'only'] : ['everyone', 'contacts', 'close', 'except', 'only']
  const [audience, setAudience] = useState(() => { try { const a = was?.audience ?? localStorage.getItem(remembered); return a && choices.includes(a) ? a : 'contacts' } catch { return 'contacts' } })
  const [people, setPeople] = useState<string[]>(was?.people ?? [])
  const [contacts, setContacts] = useState<{ id: string; name: string; phone?: string | null }[] | null>(null)
  const [q, setQ] = useState('')
  const some = audience === 'only' || audience === 'except'
  useEffect(() => { if (some && !contacts) void coreGet<{ id: string; name: string; phone?: string | null }[]>(`${base(account)}/contacts`).then(setContacts, () => setContacts([])) }, [some])
  const pick = useRef<HTMLInputElement>(null)
  const choose = async (f?: File) => {
    if (pick.current) pick.current.value = ''
    if (!f) return
    const p = await prepare(f)
    if (p.kind !== 'image' && p.kind !== 'video') { toast('A story is a photo or a video.', undefined, 'task-failed'); return }
    setFile(p)
  }
  const post = () => {
    const media = kind === 'media' ? file : null
    try { localStorage.setItem(remembered, audience) } catch { /* a convenience only */ }
    sendOut({
      account, chat: 'stories', topic: null, what: 'story', name: whatsapp ? 'your status' : 'your story', path: `${base(account)}/stories`,
      body: { text, ...(media ? {} : { background, font }), audience, people: some ? people : [] },
      look: { text, media: media && { ...facts(media), size: media.file.size } }, reply: null, file: media,
    })
    if (again) letGo(again.key)
    else dropDraft(`story/${account}/new`)
    onClose()
  }
  const ready = (kind === 'text' ? !!text.trim() : !!file) && (!some || people.length > 0)
  const shown = (contacts ?? []).filter((c) => !q || c.name.toLowerCase().includes(q.toLowerCase()) || c.phone?.replace(/\D/g, '').includes(q.replace(/\D/g, '') || '§'))
  const forWhom = audience === 'everyone' ? 'Everyone sees it for a day.' : audience === 'close' ? 'Your close friends see it for a day.' : audience === 'only' ? 'Only the people you choose see it, for a day.' : audience === 'except' ? 'Your contacts but those you choose see it, for a day.' : 'Your contacts see it for a day.'
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={whatsapp ? 'New status' : 'New story'} text={forWhom}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!ready} onClick={post}>Post</Button></>}>
      <div className="sty__compose-who">
        {whatsapp && <Segmented small value={kind} onChange={setKind} label="What it is" options={[{ value: 'text', label: 'Words' }, { value: 'media', label: 'Photo or video' }]} />}
        <Select value={audience} onChange={(a) => { setAudience(a); setPeople([]) }} label="Who sees it" options={choices.map((c) => ({ value: c, label: AUDIENCES[c] }))} />
      {some && (
        <div className="sty__people">
          <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" type="search" placeholder={audience === 'only' ? 'Find who sees it' : 'Find who does not'} aria-label="Find people" value={q} onChange={(e) => setQ(e.target.value)} /></label>
          <ul className="sty__people-list">
            {contacts === null && <li className="app-empty"><Glyph name="task-running" busy /> Reading your contacts…</li>}
            {contacts?.length === 0 && <li className="app-empty">Demido knows none of your contacts yet.</li>}
            {shown.slice(0, 200).map((c) => (
              <li key={c.id}><label className="sty__person"><input type="checkbox" aria-label={c.name} checked={people.includes(c.id)} onChange={(e) => setPeople((p) => (e.target.checked ? [...p, c.id] : p.filter((x) => x !== c.id)))} /><span>{c.name}</span>{c.phone && <span className="d-text-tertiary">{c.phone}</span>}</label></li>
            ))}
          </ul>
          <p className="sty__people-count">{people.length ? `${people.length} chosen` : audience === 'only' ? 'Choose who sees it.' : 'Choose who does not see it.'}</p>
        </div>
      )}
      {kind === 'text' ? (
        <>
          <div className="sty__compose-text" style={{ background: colour(background), fontFamily: FONTS[font].family, fontWeight: FONTS[font].weight }}>
            <textarea autoFocus maxLength={700} placeholder="Type a status" value={text} onChange={(e) => setText(e.target.value)} />
          </div>
          <div className="app-row" style={{ gap: 'var(--d-space-6)', flexWrap: 'wrap' }}>
            {BACKGROUNDS.map((b, i) => <button key={b} type="button" className="sty__swatch" aria-label={`Colour ${i + 1} of ${BACKGROUNDS.length}`} aria-pressed={b === background} style={{ background: colour(b) }} onClick={() => setBackground(b)} />)}
            <Button size="sm" variant="ghost" onClick={() => { const keys = Object.keys(FONTS).map(Number); setFont(keys[(keys.indexOf(font) + 1) % keys.length]) }}><Icon icon={Type} size="sm" />{FONTS[font].label}</Button>
          </div>
        </>
      ) : (
        <>
          <input ref={pick} type="file" accept="image/*,video/*" hidden onChange={(e) => void choose(e.target.files?.[0])} />
          {file?.preview ? (
            <button type="button" className="sty__compose-media" onClick={() => pick.current?.click()} aria-label="Pick another">
              {file.kind === 'video' ? <video src={file.preview} muted autoPlay loop playsInline /> : <img src={file.preview} alt="" />}
            </button>
          ) : <Button onClick={() => pick.current?.click()}><Icon icon={ImagePlus} size="sm" />Pick a photo or a video</Button>}
          <input className="d-input" placeholder="Add a caption" value={text} maxLength={700} onChange={(e) => setText(e.target.value)} />
        </>
      )}
      </div>
    </Dialog>
  )
}
