/* What a message carries, as WhatsApp's and Telegram's own apps show it (DECISIONS G24, G30): a photo's tiny
   picture at once and its bubble-sized one as it comes; a video's thumbnail, played as it downloads; GIFs and
   video stickers playing by themselves while they are seen; Telegram's animated stickers (Lottie); round videos;
   voice messages with their waveform; documents; places; contacts; polls to vote in; a link's preview. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { Check, ChevronLeft, ChevronRight, Copy, Download, FileText, ImageIcon, MapPin, Pause, Play, UserRound, X } from 'lucide-react'
import { toast } from '@/data/toasts'
import { Button, Icon } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { useKeysHere } from '@/ui/keys'
import './carried.css'

export interface Media {
  kind: string; mime?: string | null; size?: number | null; seconds?: number | null; width?: number | null; height?: number | null; name?: string | null; pages?: number | null
  thumb?: string | null; preview?: string | null; waveform?: string | null; lat?: number | null; lng?: number | null; address?: string | null; vcard?: string | null; live?: boolean
  emoji?: string | null; format?: string | null; round?: boolean; performer?: string | null
  question?: string | null; answers?: { text: string; option?: string; voters?: number; chosen?: boolean; correct?: boolean }[]; total?: number; closed?: boolean; quiz?: boolean; multiple?: boolean; voted?: boolean
}
export interface Link { url: string; site?: string | null; title?: string | null; description?: string | null; thumb?: string | null; photo?: string | null; large?: boolean }

const enc = encodeURIComponent
const base = (id: string) => `/linked/${enc(id)}`
export const api = (path: string) => `/api/v1${path}`
export const fileUrl = (account: string, chat: string, msg: string, download = false) => api(`${base(account)}/chats/${enc(chat)}/messages/${enc(msg)}/file${download ? '?download=true' : ''}`)
// A thumbnail Telegram was slow to give comes later (`linked.thumb`): its address changes then, so it is asked again.
const thumbCame_ = new Map<string, number>()
export const thumbCame = (account: string, chat: string, msg: string) => thumbCame_.set(`${account}/${chat}/${msg}`, Date.now())
export const thumbUrl = (account: string, chat: string, msg: string) => {
  const v = thumbCame_.get(`${account}/${chat}/${msg}`)
  return api(`${base(account)}/chats/${enc(chat)}/messages/${enc(msg)}/thumb${v ? `?v=${v}` : ''}`)
}
export const stickerUrl = (account: string, doc: string) => api(`${base(account)}/stickers/${enc(doc)}/file`)
export const tinyUrl = (b64?: string | null) => (b64 ? `data:image/jpeg;base64,${b64}` : undefined)
export const size = (n?: number | null) => (!n ? '' : n < 1024 ? `${n} B` : n < 1048576 ? `${Math.round(n / 1024)} KB` : `${(n / 1048576).toFixed(1)} MB`)
export const length = (s?: number | null) => (s == null ? '' : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`)
const bytesOf = (b64?: string | null) => (b64 ? Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)) : null)

/** Whether an element is on screen, or near it. */
export function useSeen<T extends Element>(margin = '300px') {
  const ref = useRef<T>(null)
  const [seen, setSeen] = useState(false)
  useEffect(() => {
    const el = ref.current
    if (!el) return
    const o = new IntersectionObserver(([e]) => setSeen(e.isIntersecting), { rootMargin: margin })
    o.observe(el)
    return () => o.disconnect()
  }, [margin])
  return [ref, seen] as const
}

/* ───────── Telegram's animated stickers: Lottie, gzipped ───────── */
const animations = new Map<string, Promise<unknown>>()
async function animationOf(src: string) {
  let got = animations.get(src)
  if (!got) {
    got = (async () => {
      const res = await fetch(src)
      if (!res.ok) throw new Error(`${res.status}`)
      const bytes = new Uint8Array(await res.arrayBuffer())
      const gzipped = bytes[0] === 0x1f && bytes[1] === 0x8b
      const text = gzipped ? await new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'))).text() : new TextDecoder().decode(bytes)
      return JSON.parse(text) as unknown
    })()
    animations.set(src, got)
    got.catch(() => animations.delete(src))
  }
  return got
}

/** A Lottie animation, playing while it is seen (or, with `hover`, while the pointer is on it). */
export function Lottie({ src, className, hover, label }: { src: string; className?: string; hover?: boolean; label?: string }) {
  const [box, seen] = useSeen<HTMLDivElement>('100px')
  const anim = useRef<{ play: () => void; pause: () => void; destroy: () => void } | null>(null)
  const [over, setOver] = useState(false)
  const [failed, setFailed] = useState(false)
  useEffect(() => {
    if (!seen || anim.current || !box.current) return
    let gone = false
    void Promise.all([animationOf(src), import('lottie-web/build/player/lottie_light_canvas')]).then(([data, lottie]) => {
      if (gone || !box.current) return
      anim.current = lottie.default.loadAnimation({ container: box.current, renderer: 'canvas', loop: true, autoplay: !hover, animationData: data, rendererSettings: { clearCanvas: true, preserveAspectRatio: 'xMidYMid meet' } })
    }, () => setFailed(true))
    return () => { gone = true }
  }, [seen, src])
  useEffect(() => () => { anim.current?.destroy(); anim.current = null }, [])
  useEffect(() => {
    if (!anim.current) return
    if (seen && (!hover || over)) anim.current.play()
    else anim.current.pause()
  }, [seen, over, hover])
  if (failed) return <span className={className} role="img" aria-label={label}>{label}</span>
  return <div ref={box} className={className} role="img" aria-label={label} onPointerEnter={() => setOver(true)} onPointerLeave={() => setOver(false)} />
}

/** A sticker of any kind: a picture (WebP), a video (WebM), or Telegram's animated one (TGS). */
export function Sticker({ src, format, emoji, className = 'wa__sticker', hover, label }: { src: string; format?: string | null; emoji?: string | null; className?: string; hover?: boolean; label?: string }) {
  const [ref, seen] = useSeen<HTMLVideoElement>()
  const said = label ?? (emoji ? `${emoji} sticker` : 'A sticker')
  if (format === 'tgs') return <Lottie src={src} className={className} hover={hover} label={said} />
  if (format === 'webm' || format === 'mp4') {
    return <video ref={ref} className={className} src={seen ? src : undefined} autoPlay={!hover} loop muted playsInline aria-label={said}
      onPointerEnter={(e) => hover && void e.currentTarget.play().catch(() => {})} onPointerLeave={(e) => hover && e.currentTarget.pause()} />
  }
  return <StickerPicture src={src} emoji={emoji} className={className} label={said} />
}

/** A sticker's picture; one that cannot be shown says what it was. */
function StickerPicture({ src, emoji, className, label }: { src: string; emoji?: string | null; className: string; label: string }) {
  const [failed, setFailed] = useState(false)
  if (failed) return <span className={`${className} wa__sticker-gone`} data-word={emoji ? undefined : ''} role="img" aria-label={label}>{emoji || 'Sticker'}</span>
  return <img className={className} src={src} alt={label} loading="lazy" onError={() => setFailed(true)} />
}

/* ───────── a voice message: its waveform, played, moved through, faster ───────── */
export function Voice({ src, seconds, waveform, mine, song }: { src: string; seconds?: number | null; waveform?: string | null; mine: boolean; /** Nobody measured its waves: a plain line. */ song?: boolean }) {
  const audio = useRef<HTMLAudioElement>(null)
  const [playing, setPlaying] = useState(false)
  const [at, setAt] = useState(0)
  const [rate, setRate] = useState(1)
  const [total, setTotal] = useState(seconds ?? 0)
  const bars = useMemo(() => {
    const raw = bytesOf(waveform)
    if (!raw?.length) return Array.from({ length: 48 }, (_, i) => 20 + ((i * 37) % 50))
    const out: number[] = []
    for (let i = 0; i < 48; i++) out.push(Math.max(6, raw[Math.floor((i * raw.length) / 48)] ?? 0))
    return out
  }, [waveform])
  const toggle = () => {
    const a = audio.current
    if (!a) return
    if (a.paused) void a.play().catch((e: Error) => toast(`Not played. ${e.message}`, undefined, 'task-failed'))
    else a.pause()
  }
  const done = total ? at / total : 0
  const step = (by: number) => { const a = audio.current; if (a && total) { a.currentTime = Math.max(0, Math.min(total, a.currentTime + by)); setAt(a.currentTime) } }
  return (
    <div className="wa__voice" data-mine={mine ? '' : undefined}>
      <audio ref={audio} src={src} preload="none" onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => { setPlaying(false); setAt(0) }}
        onTimeUpdate={(e) => setAt(e.currentTarget.currentTime)} onLoadedMetadata={(e) => { if (Number.isFinite(e.currentTarget.duration)) setTotal(e.currentTarget.duration) }} />
      <Button size="sm" variant="ghost" iconOnly aria-label={playing ? 'Pause' : 'Play'} onClick={toggle}><Icon icon={playing ? Pause : Play} /></Button>
      <button type="button" className="wa__wave" aria-label={song ? 'Move through the song' : 'Move through the voice message'} title="Left and right arrows: 5 seconds" onKeyDown={(e) => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); step(e.key === 'ArrowLeft' ? -5 : 5) } }} onClick={(e) => {
        const a = audio.current
        const r = e.currentTarget.getBoundingClientRect()
        // Pressed with a key, it has no place to go to.
        if (!e.detail) { toggle(); return }
        if (a && total) { a.currentTime = ((e.clientX - r.left) / r.width) * total; if (a.paused) void a.play().catch(() => {}) }
      }}>
        {song ? <i className="wa__line"><i style={{ scale: `${done} 1` }} /></i> : bars.map((b, i) => <span key={i} style={{ height: `${Math.min(100, b)}%` }} data-played={i / bars.length < done ? '' : undefined} />)}
      </button>
      <span className="d-type-caption d-text-tertiary wa__voice-time">{length(playing || at ? at : total)}</span>
      <button type="button" className="d-chip wa__rate" onClick={() => { const r = rate === 1 ? 1.5 : rate === 1.5 ? 2 : 1; setRate(r); if (audio.current) audio.current.playbackRate = r }}>{rate}×</button>
    </div>
  )
}

/** A photo: its tiny picture at once, its bubble-sized one as it comes, the whole one on opening. */
function Photo({ src, shown, tiny, ratio, onOpen }: { src: string; shown?: string; tiny?: string; ratio?: string; onOpen: () => void }) {
  const [use, setUse] = useState(shown ?? src)
  const [failed, setFailed] = useState(false)
  useEffect(() => { setUse(shown ?? src); setFailed(false) }, [shown, src])
  if (failed) return <a className="wa__doc" data-why="" href={`${src}?download=true`}><span className="wa__doc-icon"><Icon icon={ImageIcon} /></span><span className="wa__doc-text"><strong>Photo</strong><span className="d-type-caption">Not fetched. Press to save it, or open it on your phone.</span></span></a>
  return (
    <button type="button" className="wa__photo" style={{ aspectRatio: ratio, backgroundImage: tiny ? `url(${tiny})` : undefined }} onClick={onOpen}>
      <img src={use} alt="A photo" loading="lazy" onError={() => (use !== src ? setUse(src) : setFailed(true))} />
    </button>
  )
}

/** A video in a bubble: its thumbnail and length; opened, it plays as it downloads. A round one plays in place. */
function Video({ src, poster, tiny, ratio, seconds, round, onOpen }: { src: string; poster?: string; tiny?: string; ratio?: string; seconds?: number | null; round?: boolean; onOpen: () => void }) {
  const video = useRef<HTMLVideoElement>(null)
  const [playing, setPlaying] = useState(false)
  const [posterFailed, setPosterFailed] = useState(false)
  const picture = !posterFailed && poster ? poster : tiny
  if (round) {
    return (
      <button type="button" className="wa__round" onClick={() => { const v = video.current; if (!v) return; if (v.paused) void v.play().catch(() => {}); else v.pause() }} aria-label={playing ? 'Pause' : 'Play the round video'}>
        <video ref={video} src={src} poster={picture} preload="none" playsInline onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => setPlaying(false)} />
        {!playing && <span className="wa__play"><Icon icon={Play} /></span>}
        {!playing && <span className="wa__video-length">{length(seconds)}</span>}
      </button>
    )
  }
  return (
    <button type="button" className="wa__photo wa__video" style={{ aspectRatio: ratio, backgroundImage: tiny ? `url(${tiny})` : undefined }} onClick={onOpen}>
      {picture ? <img src={picture} alt="" onError={() => setPosterFailed(true)} /> : <span className="wa__video-none" />}
      <span className="wa__play"><Icon icon={Play} /></span>
      <span className="wa__video-length">{length(seconds)}</span>
    </button>
  )
}

/** A GIF: plays by itself, over and over, without sound, while it is seen. */
function Gif({ src, poster, tiny, ratio, onOpen }: { src: string; poster?: string; tiny?: string; ratio?: string; onOpen: () => void }) {
  const [ref, seen] = useSeen<HTMLVideoElement>()
  return (
    <button type="button" className="wa__photo wa__gif" style={{ aspectRatio: ratio, backgroundImage: tiny ? `url(${tiny})` : undefined }} onClick={onOpen}>
      <video ref={ref} src={seen ? src : undefined} poster={poster ?? tiny} autoPlay loop muted playsInline preload="none" />
      <span className="wa__video-length">GIF</span>
    </button>
  )
}

/** A poll: its answers to pick (one, or several), then how the votes went. */
export function Poll({ media, mine, onVote }: { media: Media; mine: boolean; onVote: (options: string[]) => Promise<void> }) {
  const answers = media.answers ?? []
  const [picked, setPicked] = useState<string[]>([])
  const [busy, setBusy] = useState(false)
  const voted = !!media.voted
  const results = voted || media.closed
  const total = media.total || answers.reduce((n, a) => n + (a.voters ?? 0), 0)
  const key = (a: { option?: string; text: string }) => a.option ?? a.text
  const vote = async (options: string[]) => {
    setBusy(true)
    try { await onVote(options); setPicked([]) } catch (e) { toast(`Not voted. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  return (
    <div className="wa__poll" data-mine={mine ? '' : undefined}>
      <strong className="wa__poll-q">{media.question}</strong>
      <span className="d-type-caption d-text-tertiary">{media.closed ? 'Final results' : media.quiz ? 'Quiz' : media.multiple ? 'Pick one or more' : 'Pick one'}</span>
      <ul className="wa__poll-answers">
        {answers.map((a) => {
          const share = total ? Math.round(((a.voters ?? 0) / total) * 100) : 0
          const on = picked.includes(key(a))
          return (
            <li key={key(a)}>
              <button type="button" className="wa__poll-answer" disabled={busy || (results && !media.multiple) || !!media.closed} data-chosen={a.chosen ? '' : undefined} data-picked={on ? '' : undefined}
                onClick={() => { if (results) return; if (media.multiple) setPicked((p) => (on ? p.filter((x) => x !== key(a)) : [...p, key(a)])); else void vote([key(a)]) }}>
                <span className="wa__poll-mark">{a.chosen || on ? <Icon icon={Check} size="sm" /> : null}</span>
                <span className="wa__poll-text">{a.text}{media.quiz && results && a.correct && ' ✓'}</span>
                {results && <span className="wa__poll-share">{share}%</span>}
                {results && <span className="wa__poll-bar"><i style={{ scale: `${share / 100} 1` }} /></span>}
              </button>
            </li>
          )
        })}
      </ul>
      <span className="wa__poll-foot">
        <span className="d-type-caption d-text-tertiary">{total === 1 ? '1 vote' : `${total} votes`}</span>
        {media.multiple && !results && picked.length > 0 && <Button size="sm" variant="primary" disabled={busy} onClick={() => void vote(picked)}>Vote</Button>}
        {voted && !media.closed && <button type="button" className="app-link d-type-caption" disabled={busy} onClick={() => void vote([])}>Take my vote back</button>}
      </span>
    </div>
  )
}

/** A link's preview, under the words: the site, the title, a line of what it is, its picture. */
export function LinkCard({ link, picture }: { link: Link; picture?: string }) {
  const [failed, setFailed] = useState(false)
  const img = !failed ? picture ?? tinyUrl(link.thumb) : tinyUrl(link.thumb)
  let host = ''
  try { host = new URL(link.url).hostname.replace(/^www\./, '') } catch { /* not a web link */ }
  return (
    <a className="wa__linkcard" data-picture={img ? '' : undefined} data-large={link.large && img ? '' : undefined} href={link.url} target="_blank" rel="noreferrer noopener" onClick={(e) => e.stopPropagation()}>
      {img && <img src={img} alt="" loading="lazy" onError={() => setFailed(true)} />}
      <span className="wa__linkcard-text">
        <span className="wa__linkcard-site">{link.site || host}</span>
        {link.title && <strong>{link.title}</strong>}
        {link.description && <span className="wa__linkcard-desc">{link.description}</span>}
      </span>
    </a>
  )
}

/** One thing to look at over the whole window: whose it is and when, and the words under it. */
export interface Seen { src: string; kind: 'image' | 'video'; who?: string; when?: string; words?: string }

/** A photo or a video, the whole window; the others of the chat before and after it, with the arrows. */
export function Lightbox({ src, kind, all = [], onGo, onClose }: { src: string; kind: 'image' | 'video'; all?: Seen[]; onGo?: (to: Seen) => void; onClose: () => void }) {
  const whole = useRef<HTMLDivElement>(null)
  const at = all.findIndex((s) => s.src === src)
  const before = at > 0 ? all[at - 1] : undefined, after = at >= 0 ? all[at + 1] : undefined
  const about = all[at]
  // Keys come here, and go back to where they were when it closes.
  useEffect(() => {
    const was = whole.current?.ownerDocument.activeElement as HTMLElement | null
    whole.current?.focus()
    return () => was?.focus?.({ preventScroll: true })
  }, [])
  useKeysHere(whole, true, (e) => {
    if (e.key === 'Escape') { e.preventDefault(); onClose() }
    if (e.key === 'Tab') {
      // The keyboard stays with what is over everything.
      const its = [...whole.current!.querySelectorAll<HTMLElement>('a[href], button, video')], now = its.indexOf(whole.current!.ownerDocument.activeElement as HTMLElement)
      if (e.shiftKey ? now <= 0 : now === its.length - 1) { e.preventDefault(); its.at(e.shiftKey ? -1 : 0)?.focus() }
    }
    const to = e.key === 'ArrowLeft' ? before : e.key === 'ArrowRight' ? after : undefined
    // In a video that has the keys, the arrows move through the video.
    if (to && !(e.target instanceof HTMLVideoElement)) { e.preventDefault(); onGo?.(to) }
  })
  return (
    <div className="wa__lightbox" ref={whole} role="dialog" aria-modal="true" aria-label={kind === 'image' ? 'Photo' : 'Video'} tabIndex={-1} onClick={onClose}>
      <div className="wa__lightbox-bar" onClick={(e) => e.stopPropagation()}>
        {about && <span className="wa__lightbox-about"><strong dir="auto">{about.who}</strong><span>{about.when}</span></span>}
        {all.length > 1 && at >= 0 && <span className="wa__lightbox-n">{at + 1} of {all.length}</span>}
        {/* One that is still on its way is the person's own file, which they have. */}
        {!src.startsWith('blob:') && <a className="d-button d-button--ghost" href={`${src}${src.includes('?') ? '&' : '?'}download=true`} download><Icon icon={Download} />Save</a>}
        <Button variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} /></Button>
      </div>
      {before && <span className="wa__lightbox-go" data-to="before" onClick={(e) => e.stopPropagation()}><Button variant="ghost" iconOnly aria-label="The one before" onClick={() => onGo?.(before)}><Icon icon={ChevronLeft} /></Button></span>}
      {after && <span className="wa__lightbox-go" data-to="after" onClick={(e) => e.stopPropagation()}><Button variant="ghost" iconOnly aria-label="The next one" onClick={() => onGo?.(after)}><Icon icon={ChevronRight} /></Button></span>}
      {kind === 'image' ? <img key={src} src={src} alt={about?.words || 'A photo'} onClick={(e) => e.stopPropagation()} /> : <video key={src} src={src} controls autoPlay preload="auto" onClick={(e) => e.stopPropagation()} />}
      {about?.words && <p className="wa__lightbox-words" dir="auto" onClick={(e) => e.stopPropagation()}>{about.words}</p>}
    </div>
  )
}

export interface Carrier { chat: string; id: string; mine: boolean; media: Media | null }

/** What a message carries, as its service shows it. `local`: the address of its file here, for one that is on its way or
    was sent from this window: nothing is fetched back that the person has just given. */
export function Carried({ line, account, service, local, onOpen, onVote }: { line: Carrier; account: string; service: string; local?: string; onOpen: (src: string, kind: 'image' | 'video') => void; onVote?: (options: string[]) => Promise<void> }) {
  const m = line.media
  if (!m) return null
  const src = local ?? fileUrl(account, line.chat, line.id)
  const tiny = tinyUrl(m.thumb)
  // Telegram's bubble-sized picture is fetched apart; WhatsApp's thumbnail is in the message.
  // Telegram's and Discord's smaller ones are fetched by the core (Discord's from its own proxy, G36).
  const shown = local === undefined && (service === 'telegram' || service === 'discord') && m.preview ? thumbUrl(account, line.chat, line.id) : undefined
  const ratio = m.width && m.height ? `${m.width} / ${m.height}` : undefined
  switch (m.kind) {
    case 'image':
      return <Photo src={src} shown={shown} tiny={tiny} ratio={ratio} onOpen={() => onOpen(src, 'image')} />
    case 'sticker':
      return <Sticker src={src} format={m.format} emoji={m.emoji} />
    case 'gif':
      return <Gif src={src} poster={shown} tiny={tiny} ratio={ratio} onOpen={() => onOpen(src, 'video')} />
    case 'video':
      return <Video src={src} poster={shown} tiny={tiny} ratio={ratio} seconds={m.seconds} round={m.round} onOpen={() => onOpen(src, 'video')} />
    case 'voice':
      return <Voice src={src} seconds={m.seconds} waveform={m.waveform} mine={line.mine} />
    case 'audio':
      return (
        <div className="wa__song" data-picture={shown || tiny ? '' : undefined}>
          {(shown || tiny) && <img src={shown ?? tiny} alt="" />}
          <span className="wa__song-text"><strong>{m.name ?? 'Audio'}</strong>{m.performer && <span className="d-type-caption d-text-tertiary">{m.performer}</span>}<Voice src={src} seconds={m.seconds} mine={line.mine} song /></span>
        </div>
      )
    case 'document':
      return (
        <a className="wa__doc" href={local === undefined ? fileUrl(account, line.chat, line.id, true) : local || undefined} download={m.name ?? undefined}>
          {shown || tiny ? <img className="wa__doc-thumb" src={shown ?? tiny} alt="" /> : <span className="wa__doc-icon"><Icon icon={FileText} /></span>}
          <span className="wa__doc-text"><strong>{m.name ?? 'Document'}</strong><span className="d-type-caption d-text-tertiary">{[m.pages ? `${m.pages} pages` : '', size(m.size), (m.mime ?? '').split('/').pop()?.toUpperCase()].filter(Boolean).join(' · ')}</span></span>
          <Icon icon={Download} size="sm" />
        </a>
      )
    case 'location':
      return (
        <a className="wa__doc" href={`https://www.openstreetmap.org/?mlat=${m.lat}&mlon=${m.lng}#map=16/${m.lat}/${m.lng}`} target="_blank" rel="noreferrer noopener">
          <span className="wa__doc-icon"><Icon icon={MapPin} /></span>
          <span className="wa__doc-text"><strong>{m.live ? 'Live location' : m.name || 'Location'}</strong><span className="d-type-caption d-text-tertiary">{m.address || `${m.lat?.toFixed(5)}, ${m.lng?.toFixed(5)}`}</span></span>
        </a>
      )
    case 'contact': {
      const number = m.vcard?.match(/TEL[^:]*:([^\n\r]+)/)?.[1] ?? ''
      return (
        <div className="wa__doc">
          <span className="wa__doc-icon"><Icon icon={UserRound} /></span>
          <span className="wa__doc-text"><strong>{m.name || 'Contact'}</strong><span className="d-type-caption d-text-tertiary">{number}</span></span>
          {number && <Button size="sm" variant="ghost" iconOnly aria-label="Copy the number" onClick={() => void copyText(number)}><Icon icon={Copy} size="sm" /></Button>}
        </div>
      )
    }
    case 'poll':
      return <Poll media={m} mine={line.mine} onVote={onVote ?? (async () => {})} />
    default:
      return null
  }
}

/** Photos and videos sent together: a grid, as an album shows them. */
export function Album({ lines, account, service, onOpen }: { lines: Carrier[]; account: string; service: string; onOpen: (src: string, kind: 'image' | 'video') => void }) {
  const shown = lines.slice(0, 4)
  return (
    <div className="wa__album" data-count={Math.min(4, lines.length)}>
      {shown.map((l, i) => {
        const m = l.media!
        const src = fileUrl(account, l.chat, l.id)
        const pic = (service === 'telegram' || service === 'discord') && m.preview ? thumbUrl(account, l.chat, l.id) : m.kind === 'image' && service !== 'telegram' ? src : tinyUrl(m.thumb)
        return (
          <button key={l.id} type="button" style={{ backgroundImage: m.thumb ? `url(${tinyUrl(m.thumb)})` : undefined }} onClick={() => onOpen(src, m.kind === 'image' ? 'image' : 'video')}>
            {pic && <img src={pic} alt="" loading="lazy" />}
            {m.kind !== 'image' && <span className="wa__play"><Icon icon={Play} /></span>}
            {i === 3 && lines.length > 4 && <span className="wa__album-more">+{lines.length - 4}</span>}
          </button>
        )
      })}
    </div>
  )
}
