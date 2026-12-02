/* Stories (Telegram) and status (WhatsApp), as their own apps show them (DECISIONS G31): a row of the people who
   posted in the last day above the chats, a ring around those not yet seen; opened, each fills the window, one
   after the other, five seconds a photo and a video its own length, with a line to answer it. The person's own
   are first: posted as words on a colour (WhatsApp) or a photo or a video with a caption, and taken back. Seeing
   one tells its poster only where the account sends read receipts. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { ChevronLeft, ChevronRight, ImagePlus, Pause, Play, Plus, SendHorizontal, Trash2, Type, X } from 'lucide-react'
import { coreSend } from '@/data/core'
import { toast } from '@/data/store'
import { Button, Dialog, Icon, Segmented } from '@/ui'
import { api, type Media } from './carried'
import { prepare, type Pending } from './files'
import { Words, type Entity } from './words'

export interface Story { who: string; who_name: string; id: string; at: number; expires: number; text: string; media: Media | null; extra: { background?: number; font?: number; entities?: Entity[] } | null; seen: boolean; mine: boolean; file: boolean }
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
const ago = (ms: number) => {
  const m = Math.max(1, Math.round((Date.now() - ms) / 60_000))
  return m < 60 ? `${m} min ago` : `${Math.round(m / 60)} h ago`
}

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

/** The row above the chats. */
export function StoriesRow({ people, picture, onOpen, onNew, service }: { people: Poster[]; picture: (who: string, name: string) => ReactNode; onOpen: (who: string) => void; onNew: () => void; service: string }) {
  const mine = people.find((p) => p.mine)
  const others = people.filter((p) => !p.mine)
  return (
    <div className="sty__row" aria-label={service === 'telegram' ? 'Stories' : 'Status'}>
      <button type="button" className="sty__who" onClick={() => (mine ? onOpen(mine.who) : onNew())}>
        <span className="sty__ring" data-seen="">{mine ? picture(mine.who, 'You') : <span className="sty__add"><Icon icon={Plus} /></span>}</span>
        <span className="sty__name">{mine ? (service === 'telegram' ? 'Your story' : 'My status') : service === 'telegram' ? 'Add story' : 'Add status'}</span>
      </button>
      {mine && <button type="button" className="sty__more" aria-label="Post another" onClick={onNew}><Icon icon={Plus} size="sm" /></button>}
      {others.map((p) => (
        <button key={p.who} type="button" className="sty__who" onClick={() => onOpen(p.who)} title={p.name}>
          <span className="sty__ring" data-seen={p.unseen ? undefined : ''}>{picture(p.who, p.name)}</span>
          <span className="sty__name">{p.name}</span>
        </button>
      ))}
      {!others.length && <span className="sty__none d-type-caption d-text-tertiary">{service === 'telegram' ? 'No new stories from your contacts.' : 'No status updates from your contacts in the last day.'}</span>}
    </div>
  )
}

/** One person's stories after another, the whole window. */
export function StoryViewer({ account, people, start, onClose, onChanged }: { account: string; people: Poster[]; start: string; onClose: () => void; onChanged: () => void }) {
  const [pi, setPi] = useState(Math.max(0, people.findIndex((p) => p.who === start)))
  const p = people[pi]
  const [si, setSi] = useState(() => { const i = p?.stories.findIndex((s) => !s.seen) ?? 0; return i < 0 ? 0 : i })
  const [paused, setPaused] = useState(false)
  const [progress, setProgress] = useState(0)
  const [reply, setReply] = useState('')
  const video = useRef<HTMLVideoElement>(null)
  const s = p?.stories[si]
  const next = () => {
    if (!p) return
    if (si + 1 < p.stories.length) setSi(si + 1)
    else if (pi + 1 < people.length) { setPi(pi + 1); setSi(0) }
    else onClose()
  }
  const back = () => {
    if (si > 0) setSi(si - 1)
    else if (pi > 0) { setPi(pi - 1); setSi(Math.max(0, people[pi - 1].stories.length - 1)) }
  }
  // Seen once shown; a photo or words for five seconds, a video its own length.
  useEffect(() => {
    if (!s) return
    setProgress(0)
    if (!s.seen && !s.mine) void coreSend('POST', `${base(account)}/stories/${encodeURIComponent(s.who)}/${encodeURIComponent(s.id)}/seen`).then(onChanged, () => {})
  }, [s?.who, s?.id])
  useEffect(() => {
    if (!s || paused || s.media?.kind === 'video') return
    const t = window.setInterval(() => setProgress((v) => { if (v >= 1) { window.clearInterval(t); next(); return 1 } return v + 0.02 }), 100)
    return () => window.clearInterval(t)
  }, [s?.id, paused, pi])
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement)?.tagName === 'INPUT') return
      if (e.key === 'Escape') onClose()
      else if (e.key === 'ArrowRight') next()
      else if (e.key === 'ArrowLeft') back()
      else if (e.key === ' ') { e.preventDefault(); setPaused((v) => !v) }
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  })
  useEffect(() => { const v = video.current; if (v) { if (paused) v.pause(); else void v.play().catch(() => {}) } }, [paused])
  if (!p || !s) return null
  const send = async () => {
    const text = reply.trim()
    if (!text) return
    try { await coreSend('POST', `${base(account)}/stories/${encodeURIComponent(s.who)}/${encodeURIComponent(s.id)}/reply`, { text }); setReply(''); toast(`Sent to ${p.name}.`) } catch (e) { toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const remove = async () => {
    try { await coreSend('DELETE', `${base(account)}/stories/${encodeURIComponent(s.id)}`); onChanged(); if (p.stories.length === 1) onClose(); else next() } catch (e) { toast(`Not taken away. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const font = FONTS[s.extra?.font ?? 0] ?? FONTS[0]
  return (
    <div className="sty__view" role="dialog" aria-label={`${p.name}'s ${s.media ? 'story' : 'status'}`}>
      <div className="sty__stage" onPointerDown={() => setPaused(true)} onPointerUp={() => setPaused(false)}>
        <div className="sty__bars">{p.stories.map((x, i) => <span key={x.id}><span style={{ width: `${i < si ? 100 : i === si ? Math.min(100, progress * 100) : 0}%` }} /></span>)}</div>
        <div className="sty__head" onPointerDown={(e) => e.stopPropagation()}>
          <span className="sty__head-who"><strong>{p.name}</strong><span>{ago(s.at)}</span></span>
          <Button size="sm" variant="ghost" iconOnly aria-label={paused ? 'Play' : 'Pause'} onClick={() => setPaused(!paused)}><Icon icon={paused ? Play : Pause} /></Button>
          {s.mine && <Button size="sm" variant="ghost" iconOnly aria-label="Take it away" onClick={() => void remove()}><Icon icon={Trash2} /></Button>}
          <Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} /></Button>
        </div>
        {s.media?.kind === 'video' ? (
          <video ref={video} key={s.id} className="sty__media" src={storyFile(account, s)} autoPlay playsInline onEnded={next} onTimeUpdate={(e) => setProgress(e.currentTarget.currentTime / (e.currentTarget.duration || 1))} />
        ) : s.media ? (
          <img key={s.id} className="sty__media" src={storyFile(account, s)} alt="" />
        ) : (
          <div className="sty__text" style={{ background: colour(s.extra?.background), fontFamily: font.family, fontWeight: font.weight }}><span>{s.text}</span></div>
        )}
        {s.media && s.text && <p className="sty__caption"><Words text={s.text} entities={s.extra?.entities} service={s.extra?.entities ? 'telegram' : 'whatsapp'} /></p>}
        <button type="button" className="sty__nav sty__nav--back" aria-label="Back" onPointerDown={(e) => e.stopPropagation()} onClick={back}><Icon icon={ChevronLeft} /></button>
        <button type="button" className="sty__nav sty__nav--next" aria-label="Next" onPointerDown={(e) => e.stopPropagation()} onClick={next}><Icon icon={ChevronRight} /></button>
        {!s.mine && (
          <form className="sty__reply" onPointerDown={(e) => e.stopPropagation()} onSubmit={(e) => { e.preventDefault(); void send() }}>
            <input className="d-input" placeholder={`Answer ${p.name}`} value={reply} onFocus={() => setPaused(true)} onBlur={() => setPaused(false)} onChange={(e) => setReply(e.target.value)} />
            <Button variant="primary" size="sm" iconOnly type="submit" aria-label="Send" disabled={!reply.trim()}><Icon icon={SendHorizontal} /></Button>
          </form>
        )}
      </div>
    </div>
  )
}

/** A story or a status to post: words on a colour (WhatsApp), or a photo or a video with a caption. */
export function StoryComposer({ account, service, onPosted, onClose }: { account: string; service: string; onPosted: () => void; onClose: () => void }) {
  const whatsapp = service === 'whatsapp'
  const [kind, setKind] = useState<'text' | 'media'>(whatsapp ? 'text' : 'media')
  const [text, setText] = useState('')
  const [background, setBackground] = useState(BACKGROUNDS[0])
  const [font, setFont] = useState(0)
  const [file, setFile] = useState<Pending | null>(null)
  const [busy, setBusy] = useState(false)
  const pick = useRef<HTMLInputElement>(null)
  const choose = async (f?: File) => {
    if (pick.current) pick.current.value = ''
    if (!f) return
    const p = await prepare(f)
    if (p.kind !== 'image' && p.kind !== 'video') { toast('A story is a photo or a video.', undefined, 'task-failed'); return }
    setFile(p)
  }
  const post = async () => {
    setBusy(true)
    try {
      let out: Record<string, unknown> = { text }
      if (kind === 'media') {
        if (!file) throw new Error('Pick a photo or a video.')
        const res = await fetch(api(`${base(account)}/uploads`), { method: 'POST', body: file.file, headers: { 'content-type': 'application/octet-stream' } })
        const answer = await res.json().catch(() => null)
        if (!res.ok) throw new Error(answer?.error?.message ?? `The core answered ${res.status}.`)
        out = { text, file: { upload: answer.upload, kind: file.kind, name: file.file.name, mime: file.file.type, width: file.width, height: file.height, seconds: file.seconds, thumb: file.thumb } }
      } else out = { text, background, font }
      await coreSend('POST', `${base(account)}/stories`, out)
      onPosted()
      onClose()
    } catch (e) { toast(`Not posted. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  const ready = kind === 'text' ? !!text.trim() : !!file
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={whatsapp ? 'New status' : 'New story'} text={whatsapp ? 'Your contacts see it for a day.' : 'Your contacts see it for a day.'}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ready} onClick={() => void post()}>{busy ? 'Posting…' : 'Post'}</Button></>}>
      {whatsapp && <Segmented small value={kind} onChange={setKind} label="What it is" options={[{ value: 'text', label: 'Words' }, { value: 'media', label: 'Photo or video' }]} />}
      {kind === 'text' ? (
        <>
          <div className="sty__compose-text" style={{ background: colour(background), fontFamily: FONTS[font].family, fontWeight: FONTS[font].weight }}>
            <textarea autoFocus maxLength={700} placeholder="Type a status" value={text} onChange={(e) => setText(e.target.value)} />
          </div>
          <div className="app-row" style={{ gap: 'var(--d-space-6)', flexWrap: 'wrap' }}>
            {BACKGROUNDS.map((b) => <button key={b} type="button" className="sty__swatch" aria-label="This colour" aria-pressed={b === background} style={{ background: colour(b) }} onClick={() => setBackground(b)} />)}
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
    </Dialog>
  )
}
