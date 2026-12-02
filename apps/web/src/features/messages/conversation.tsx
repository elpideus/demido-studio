/* A chat app's chats and conversations, for real (DECISIONS G21, G24): what WhatsApp's own app shows, kept by the
   core and fetched through it. The list: profile pictures, pinned first, archived apart, muted, unread, typing.
   A conversation: days, bubbles with what they carry (photos, videos, voice messages with their waveform, audio,
   documents, stickers, places, contacts), replies, reactions, edits and deletions, ticks; the person replies,
   reacts, edits and deletes their own, sends photos, videos and files with a caption, and records voice messages.
   What others write is shown as data, and links in it open in the person's own browser. */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  Archive, ArchiveRestore, BellOff, Check, CheckCheck, ChevronDown, Copy, Download, FileText, Forward, Hash, ImageIcon, Info, MapPin, MessagesSquare,
  Mic, Paperclip, Pause, Pencil, Pin, PinOff, Play, RefreshCw, Reply, Search, SendHorizontal, Smile, Trash2, UserRound, X,
} from 'lucide-react'
import { useNavigate } from 'react-router'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { newSession, say } from '@/data/real-sessions'
import { toast } from '@/data/store'
import { Button, ContextMenu, Dialog, Empty, Glyph, Icon, Menu, Switch, Tip, type MenuEntry } from '@/ui'
import { EmojiButton, ReactionButton } from '@/ui/emoji'
import { Avatar } from './chat'
import type { Service } from './data'
import type { LinkedAccount } from './linked'

export interface Media { kind: string; mime?: string | null; size?: number | null; seconds?: number | null; width?: number | null; height?: number | null; name?: string | null; pages?: number | null; thumb?: string | null; waveform?: string | null; lat?: number | null; lng?: number | null; address?: string | null; vcard?: string | null; live?: boolean }
export interface Chat { account: string; id: string; name: string; kind: 'direct' | 'group' | 'channel'; place: string | null; last_at: number | null; last_text: string; unread: number; pinned: boolean; archived: boolean; muted_until: number; about: string | null; members: { id: string; name?: string | null; admin?: boolean }[] | null }
export interface Line { chat: string; id: string; from_id: string; from_name: string; mine: boolean; text: string; at: number; media: Media | null; file: boolean; quote: { id: string; from_id?: string | null; text?: string } | null; reactions: { from_id: string; from_name?: string; mine?: boolean; emoji: string }[]; edited: boolean; deleted: boolean; forwarded: boolean; state: string | null }

const base = (id: string) => `/linked/${encodeURIComponent(id)}`
const api = (path: string) => `/api/v1${path}`
const fileUrl = (account: string, chat: string, msg: string, download = false) => api(`${base(account)}/chats/${encodeURIComponent(chat)}/messages/${encodeURIComponent(msg)}/file${download ? '?download=true' : ''}`)
const nameOf = (c: { id: string; name: string }) => (c.id.endsWith('@lid') && c.name === c.id.split('@')[0] ? 'Not in your contacts' : c.name)
const clock = (ms: number) => new Date(ms).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
const listTime = (ms: number | null) => {
  if (!ms) return ''
  const d = new Date(ms)
  const days = Math.floor((new Date().setHours(0, 0, 0, 0) - new Date(ms).setHours(0, 0, 0, 0)) / 86_400_000)
  return days === 0 ? clock(ms) : days === 1 ? 'Yesterday' : days < 7 ? d.toLocaleDateString(undefined, { weekday: 'long' }) : d.toLocaleDateString()
}
const dayOf = (ms: number) => {
  const days = Math.floor((new Date().setHours(0, 0, 0, 0) - new Date(ms).setHours(0, 0, 0, 0)) / 86_400_000)
  return days === 0 ? 'Today' : days === 1 ? 'Yesterday' : new Date(ms).toLocaleDateString(undefined, { weekday: days < 7 ? 'long' : undefined, day: 'numeric', month: 'long', year: days > 300 ? 'numeric' : undefined })
}
const size = (n?: number | null) => (!n ? '' : n < 1024 ? `${n} B` : n < 1048576 ? `${Math.round(n / 1024)} KB` : `${(n / 1048576).toFixed(1)} MB`)
const length = (s?: number | null) => (s == null ? '' : `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`)
const bytesOf = (b64?: string | null) => (b64 ? Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)) : null)
const toB64 = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes))

/* ───────── profile pictures: fetched once, the missing ones remembered ───────── */
const noPicture = new Set<string>()
export function Picture({ account, who, name, group, large, version = 0 }: { account: string; who: string; name: string; group?: boolean; large?: boolean; version?: number }) {
  const key = `${account}/${who}/${version}`
  const [failed, setFailed] = useState(noPicture.has(key))
  useEffect(() => setFailed(noPicture.has(key)), [key])
  if (failed) return <Avatar name={name} group={group} size={large ? 'xl' : undefined} />
  return <img className={`d-avatar msgs__avatar wa__picture${large ? ' msgs__avatar--xl' : ''}`} src={api(`${base(account)}/pictures/${encodeURIComponent(who)}${version ? `?v=${version}` : ''}`)} alt="" loading="lazy" onError={() => { noPicture.add(key); setFailed(true) }} />
}

/** What others write: words, with its links made links (to the person's own browser). */
function Words({ text }: { text: string }) {
  const parts = text.split(/(https?:\/\/[^\s<>"]+)/g)
  return <>{parts.map((p, i) => (i % 2 ? <a key={i} href={p} target="_blank" rel="noreferrer noopener">{p}</a> : p))}</>
}

function Ticks({ state }: { state: string | null }) {
  if (!state) return null
  if (state === 'sent') return <Icon icon={Check} size="sm" label="Sent" />
  const seen = state === 'read' || state === 'played'
  return <span className={seen ? 'wa__ticks wa__ticks--seen' : 'wa__ticks'}><Icon icon={CheckCheck} size="sm" label={seen ? 'Read' : 'Delivered'} /></span>
}

/* ───────── a voice message: its waveform, played, moved through, faster ───────── */
function Voice({ src, seconds, waveform, mine }: { src: string; seconds?: number | null; waveform?: string | null; mine: boolean }) {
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
  return (
    <div className="wa__voice" data-mine={mine ? '' : undefined}>
      <audio ref={audio} src={src} preload="none" onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)} onEnded={() => { setPlaying(false); setAt(0) }}
        onTimeUpdate={(e) => setAt(e.currentTarget.currentTime)} onLoadedMetadata={(e) => { if (Number.isFinite(e.currentTarget.duration)) setTotal(e.currentTarget.duration) }} />
      <Button size="sm" variant="ghost" iconOnly aria-label={playing ? 'Pause' : 'Play'} onClick={toggle}><Icon icon={playing ? Pause : Play} /></Button>
      <button type="button" className="wa__wave" aria-label="Move through the voice message" onClick={(e) => {
        const a = audio.current
        const r = e.currentTarget.getBoundingClientRect()
        if (a && total) { a.currentTime = ((e.clientX - r.left) / r.width) * total; if (a.paused) void a.play().catch(() => {}) }
      }}>
        {bars.map((b, i) => <span key={i} style={{ height: `${Math.min(100, b)}%` }} data-played={i / bars.length < done ? '' : undefined} />)}
      </button>
      <span className="d-type-caption d-text-tertiary wa__voice-time">{length(playing || at ? at : total)}</span>
      <button type="button" className="d-chip wa__rate" onClick={() => { const r = rate === 1 ? 1.5 : rate === 1.5 ? 2 : 1; setRate(r); if (audio.current) audio.current.playbackRate = r }}>{rate}×</button>
    </div>
  )
}

/** A photo: its small picture at once, the whole one as it comes; one the service no longer has says so. */
function Photo({ src, thumb, ratio, onOpen }: { src: string; thumb?: string; ratio?: string; onOpen: () => void }) {
  const [failed, setFailed] = useState(false)
  if (failed) return <a className="wa__doc" href={`${src}?download=true`}><span className="wa__doc-icon"><Icon icon={ImageIcon} /></span><span className="wa__doc-text"><strong>Photo</strong><span className="d-type-caption d-text-tertiary">Could not be fetched: try saving it, or open it on your phone</span></span></a>
  return <button type="button" className="wa__photo" style={{ aspectRatio: ratio }} onClick={onOpen}><img src={src} alt="A photo" loading="lazy" onError={() => setFailed(true)} style={{ backgroundImage: thumb ? `url(${thumb})` : undefined }} /></button>
}

/** What a message carries, as WhatsApp shows it. */
function Carried({ line, account, onOpen }: { line: Line; account: string; onOpen: (src: string, kind: 'image' | 'video') => void }) {
  const m = line.media
  if (!m) return null
  const src = fileUrl(account, line.chat, line.id)
  const thumb = m.thumb ? `data:image/jpeg;base64,${m.thumb}` : undefined
  const ratio = m.width && m.height ? `${m.width} / ${m.height}` : undefined
  switch (m.kind) {
    case 'image':
      return <Photo src={src} thumb={thumb} ratio={ratio} onOpen={() => onOpen(src, 'image')} />
    case 'sticker':
      return <img className="wa__sticker" src={src} alt="A sticker" loading="lazy" />
    case 'video':
    case 'gif':
      return (
        <button type="button" className="wa__photo wa__video" style={{ aspectRatio: ratio }} onClick={() => onOpen(src, 'video')}>
          {thumb ? <img src={thumb} alt="" /> : <span className="wa__video-none" />}
          <span className="wa__play"><Icon icon={Play} /></span>
          <span className="wa__video-length">{m.kind === 'gif' ? 'GIF' : length(m.seconds)}</span>
        </button>
      )
    case 'voice':
      return <Voice src={src} seconds={m.seconds} waveform={m.waveform} mine={line.mine} />
    case 'audio':
      return <audio className="wa__audio" src={src} controls preload="none" />
    case 'document':
      return (
        <a className="wa__doc" href={fileUrl(account, line.chat, line.id, true)} download={m.name ?? undefined}>
          <span className="wa__doc-icon"><Icon icon={FileText} /></span>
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
    case 'contact':
      return (
        <div className="wa__doc">
          <span className="wa__doc-icon"><Icon icon={UserRound} /></span>
          <span className="wa__doc-text"><strong>{m.name || 'Contact'}</strong><span className="d-type-caption d-text-tertiary">{m.vcard?.match(/TEL[^:]*:([^\n\r]+)/)?.[1] ?? ''}</span></span>
          {m.vcard && <Button size="sm" variant="ghost" iconOnly aria-label="Copy the number" onClick={() => void navigator.clipboard.writeText(m.vcard?.match(/TEL[^:]*:([^\n\r]+)/)?.[1] ?? '').then(() => toast('Copied.'))}><Icon icon={Copy} size="sm" /></Button>}
        </div>
      )
    default:
      return null
  }
}

/** A photo or a video, the whole window. */
function Lightbox({ src, kind, onClose }: { src: string; kind: 'image' | 'video'; onClose: () => void }) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === 'Escape' && onClose()
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [onClose])
  return (
    <div className="wa__lightbox" role="dialog" aria-label={kind === 'image' ? 'Photo' : 'Video'} onClick={onClose}>
      <div className="wa__lightbox-bar" onClick={(e) => e.stopPropagation()}>
        <a className="d-button d-button--ghost" href={`${src}?download=true`} download><Icon icon={Download} />Save</a>
        <Button variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} /></Button>
      </div>
      {kind === 'image' ? <img src={src} alt="" onClick={(e) => e.stopPropagation()} /> : <video src={src} controls autoPlay onClick={(e) => e.stopPropagation()} />}
    </div>
  )
}

/* ───────── a file to send: read, previewed, made small for its thumbnail ───────── */
interface Pending { file: File; kind: 'image' | 'video' | 'gif' | 'voice' | 'audio' | 'document'; preview?: string; thumb?: string; width?: number; height?: number; seconds?: number; waveform?: string }
async function prepare(file: File): Promise<Pending> {
  const kind: Pending['kind'] = file.type.startsWith('image/') && file.type !== 'image/svg+xml' ? 'image' : file.type.startsWith('video/') ? 'video' : file.type.startsWith('audio/') ? 'audio' : 'document'
  if (kind !== 'image' && kind !== 'video') return { file, kind }
  const preview = URL.createObjectURL(file)
  const element = await new Promise<HTMLImageElement | HTMLVideoElement>((resolve, reject) => {
    if (kind === 'image') { const i = new Image(); i.onload = () => resolve(i); i.onerror = () => reject(new Error('It could not be read.')); i.src = preview }
    else { const v = document.createElement('video'); v.muted = true; v.preload = 'auto'; v.onloadeddata = () => { v.currentTime = Math.min(0.5, v.duration / 2 || 0) }; v.onseeked = () => resolve(v); v.onerror = () => reject(new Error('It could not be read.')); v.src = preview }
  }).catch(() => null)
  if (!element) return { file, kind, preview }
  const width = element instanceof HTMLImageElement ? element.naturalWidth : element.videoWidth
  const height = element instanceof HTMLImageElement ? element.naturalHeight : element.videoHeight
  const scale = Math.min(1, 96 / Math.max(width, height, 1))
  const canvas = document.createElement('canvas')
  canvas.width = Math.max(1, Math.round(width * scale)); canvas.height = Math.max(1, Math.round(height * scale))
  canvas.getContext('2d')?.drawImage(element, 0, 0, canvas.width, canvas.height)
  const thumb = canvas.toDataURL('image/jpeg', 0.6).split(',')[1]
  return { file, kind, preview, thumb, width, height, seconds: element instanceof HTMLVideoElement ? Math.round(element.duration) : undefined }
}

/** A voice message recorded here: Opus, as WhatsApp's own; the core puts Chromium's WebM into Ogg. */
function useRecorder() {
  const [recording, setRecording] = useState(false)
  const [seconds, setSeconds] = useState(0)
  const [levels, setLevels] = useState<number[]>([])
  const parts = useRef<{ recorder: MediaRecorder; stream: MediaStream; chunks: Blob[]; levels: number[]; timer: number; started: number; context: AudioContext } | null>(null)
  const start = async () => {
    const stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } })
    const type = ['audio/ogg;codecs=opus', 'audio/webm;codecs=opus', 'audio/mp4'].find((t) => MediaRecorder.isTypeSupported(t))
    const recorder = new MediaRecorder(stream, type ? { mimeType: type, audioBitsPerSecond: 32000 } : undefined)
    const context = new AudioContext()
    const analyser = context.createAnalyser()
    analyser.fftSize = 512
    context.createMediaStreamSource(stream).connect(analyser)
    const buffer = new Uint8Array(analyser.fftSize)
    const state = { recorder, stream, chunks: [] as Blob[], levels: [] as number[], timer: 0, started: Date.now(), context }
    recorder.ondataavailable = (e) => e.data.size && state.chunks.push(e.data)
    state.timer = window.setInterval(() => {
      analyser.getByteTimeDomainData(buffer)
      let sum = 0
      for (const v of buffer) sum += ((v - 128) / 128) ** 2
      state.levels.push(Math.min(100, Math.round(Math.sqrt(sum / buffer.length) * 300)))
      setLevels(state.levels.slice(-40))
      setSeconds(Math.floor((Date.now() - state.started) / 1000))
    }, 100)
    recorder.start(250)
    parts.current = state
    setRecording(true); setSeconds(0); setLevels([])
  }
  const stop = (keep: boolean) => new Promise<Pending | null>((resolve) => {
    const p = parts.current
    if (!p) { resolve(null); return }
    window.clearInterval(p.timer)
    p.recorder.onstop = () => {
      p.stream.getTracks().forEach((t) => t.stop())
      void p.context.close()
      parts.current = null
      setRecording(false)
      if (!keep || !p.chunks.length) { resolve(null); return }
      const type = p.recorder.mimeType || 'audio/webm'
      const blob = new Blob(p.chunks, { type })
      // WhatsApp's waveform: 64 values from 0 to 100.
      const wave = new Uint8Array(64)
      for (let i = 0; i < 64; i++) wave[i] = p.levels[Math.floor((i * p.levels.length) / 64)] ?? 0
      const ext = type.includes('ogg') ? 'ogg' : type.includes('mp4') ? 'm4a' : 'webm'
      resolve({ file: new File([blob], `voice.${ext}`, { type }), kind: 'voice', seconds: Math.max(1, Math.round((Date.now() - p.started) / 1000)), waveform: toB64(wave) })
    }
    p.recorder.stop()
  })
  return { recording, seconds, levels, start, stop }
}

/* ───────── the details of a chat: picture, about, members, what was shared ───────── */
function Details({ account, chat, lines, version, onClose, onOpen, onSet }: { account: string; chat: Chat; lines: Line[]; version: number; onClose: () => void; onOpen: (src: string, kind: 'image' | 'video') => void; onSet: (change: { pinned?: boolean; archived?: boolean; muted?: boolean }) => void }) {
  const [info, setInfo] = useState<{ about?: string | null; phone?: string | null; members?: { id: string; name?: string | null; admin?: boolean }[]; business?: boolean } | null>(null)
  const [tab, setTab] = useState<'media' | 'docs' | 'links'>('media')
  useEffect(() => { setInfo(null); void coreGet<typeof info>(`${base(account)}/people/${encodeURIComponent(chat.id)}`).then(setInfo, () => setInfo({})) }, [chat.id])
  const media = lines.filter((l) => l.media && ['image', 'video', 'gif'].includes(l.media.kind) && !l.deleted)
  const docs = lines.filter((l) => l.media?.kind === 'document')
  const links = lines.flatMap((l) => (l.text.match(/https?:\/\/[^\s<>"]+/g) ?? []).map((u) => ({ u, l })))
  const members = info?.members ?? chat.members ?? []
  const muted = chat.muted_until !== 0
  return (
    <aside className="wa__details" aria-label="Details">
      <div className="app-side__head"><span className="d-type-headline">{chat.kind === 'group' ? 'Group info' : 'Contact info'}</span><Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} /></Button></div>
      <div className="wa__details-scroll">
        <div className="wa__details-who">
          <Picture account={account} who={chat.id} name={nameOf(chat)} group={chat.kind === 'group'} large version={version} />
          <strong className="d-type-title-3">{nameOf(chat)}</strong>
          <span className="d-text-secondary">{chat.kind === 'group' ? `Group · ${members.length} members` : info?.phone ?? (chat.id.endsWith('@s.whatsapp.net') ? `+${chat.id.split('@')[0]}` : '')}</span>
        </div>
        {(info?.about ?? chat.about) && <p className="wa__details-about" style={{ whiteSpace: 'pre-wrap' }}><Words text={(info?.about ?? chat.about) as string} /></p>}
        <div className="wa__details-actions">
          <Button size="sm" variant="ghost" onClick={() => onSet({ muted: !muted })}><Icon icon={BellOff} size="sm" />{muted ? 'Unmute' : 'Mute'}</Button>
          <Button size="sm" variant="ghost" onClick={() => onSet({ pinned: !chat.pinned })}><Icon icon={chat.pinned ? PinOff : Pin} size="sm" />{chat.pinned ? 'Unpin' : 'Pin'}</Button>
          <Button size="sm" variant="ghost" onClick={() => onSet({ archived: !chat.archived })}><Icon icon={chat.archived ? ArchiveRestore : Archive} size="sm" />{chat.archived ? 'Unarchive' : 'Archive'}</Button>
        </div>
        <div className="wa__tabs" role="tablist">
          {(['media', 'docs', 'links'] as const).map((t) => <button key={t} type="button" role="tab" aria-selected={tab === t} onClick={() => setTab(t)}>{t === 'media' ? `Media ${media.length}` : t === 'docs' ? `Docs ${docs.length}` : `Links ${links.length}`}</button>)}
        </div>
        {tab === 'media' && <div className="wa__grid">{media.map((l) => <button key={l.id} type="button" onClick={() => onOpen(fileUrl(account, l.chat, l.id), l.media!.kind === 'image' ? 'image' : 'video')}><img src={l.media!.kind === 'image' ? fileUrl(account, l.chat, l.id) : `data:image/jpeg;base64,${l.media!.thumb ?? ''}`} alt="" loading="lazy" /></button>)}{!media.length && <p className="app-empty">No photos or videos here.</p>}</div>}
        {tab === 'docs' && <div className="app-stack">{docs.map((l) => <Carried key={l.id} line={l} account={account} onOpen={onOpen} />)}{!docs.length && <p className="app-empty">No documents here.</p>}</div>}
        {tab === 'links' && <ul className="d-list">{links.map(({ u, l }, i) => <li key={`${l.id}-${i}`} className="d-row d-row--compact"><span className="d-row__text"><a href={u} target="_blank" rel="noreferrer noopener" className="d-row__title" style={{ overflowWrap: 'anywhere' }}>{u}</a><span className="d-row__sub">{l.mine ? 'You' : l.from_name} · {listTime(l.at)}</span></span></li>)}{!links.length && <li className="app-empty">No links here.</li>}</ul>}
        {chat.kind === 'group' && members.length > 0 && (
          <>
            <p className="d-list__label">{members.length} members</p>
            <ul className="d-list">
              {members.map((m) => (
                <li key={m.id} className="d-row d-row--compact">
                  <span className="d-row__lead"><Picture account={account} who={m.id} name={m.name ?? m.id.split('@')[0]} version={version} /></span>
                  <span className="d-row__text"><span className="d-row__title">{m.name ?? (m.id.endsWith('@s.whatsapp.net') ? `+${m.id.split('@')[0]}` : 'Not in your contacts')}</span></span>
                  {m.admin && <span className="d-badge d-badge--outline">admin</span>}
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
    </aside>
  )
}

/** The chats and the open one, as the service lays them out. WhatsApp's has everything; Telegram and Discord
    read and send words for now. */
export function Chats({ account, svc, onRemove }: { account: LinkedAccount; svc: Service; onRemove: () => void }) {
  const full = svc.id !== 'discord'
  const discord = svc.id === 'discord'
  const [chats, setChats] = useState<Chat[]>([])
  const [open, setOpen] = useState<string | null>(null)
  const [lines, setLines] = useState<Line[]>([])
  const [q, setQ] = useState('')
  const [found, setFound] = useState<Line[] | null>(null)
  const [archived, setArchived] = useState(false)
  const [server, setServer] = useState('home')
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const [replyTo, setReplyTo] = useState<Line | null>(null)
  const [editing, setEditing] = useState<Line | null>(null)
  const [pending, setPending] = useState<Pending[]>([])
  const [viewing, setViewing] = useState<{ src: string; kind: 'image' | 'video' } | null>(null)
  const [details, setDetails] = useState(false)
  const [typing, setTyping] = useState<Record<string, { state: string; who: string; until: number }>>({})
  const [pictures, setPictures] = useState(0)
  const [older, setOlder] = useState<'idle' | 'loading' | 'asked' | 'none'>('idle')
  const [deleting, setDeleting] = useState<Line | null>(null)
  const thread = useRef<HTMLDivElement>(null)
  const atBottom = useRef(true)
  const files = useRef<HTMLInputElement>(null)
  const lastTyping = useRef(0)
  const recorder = useRecorder()
  const navigate = useNavigate()
  /** A chat handed to a model, in a session of its own: it reads the chat with its tools, and writes only as asked. */
  const askDemido = async (what: string) => {
    if (!chat) return
    const id = await newSession()
    if (!id) return
    const named = `${svc.id}:${chat.name}`
    await say(id, `${what} (My ${svc.name} chat "${named}": read it with read_chat "${named}".)`)
    navigate(`/sessions/${encodeURIComponent(id)}`)
  }

  const readChats = useCallback(() => coreGet<Chat[]>(`${base(account.id)}/chats`).then(setChats, () => {}), [account.id])
  const readLines = useCallback((chat: string, fresh = false) => coreGet<Line[]>(`${base(account.id)}/chats/${encodeURIComponent(chat)}/messages${fresh ? '?fresh=true' : ''}`).then((l) => setLines((old) => {
    // The older ones already shown stay above the newest 200.
    const first = l[0]?.at ?? Infinity
    return [...old.filter((o) => o.chat === chat && o.at < first), ...l]
  }), (e: Error) => toast(`Not read. ${e.message}`, undefined, 'task-failed')), [account.id])
  const markRead = useCallback((chat: string) => void coreSend('POST', `${base(account.id)}/chats/${encodeURIComponent(chat)}/read`).then(() => readChats(), () => {}), [account.id, readChats])

  useEffect(() => {
    void readChats()
    const offs = [
      onCoreEvent('linked.chats', (e) => { if (e.subject === account.id) void readChats() }),
      onCoreEvent('linked.message', (e) => { if (e.subject === account.id) void readChats() }),
      onCoreEvent('linked.typing', (e) => {
        if (e.subject !== account.id) return
        const d = e.data as { chat: string; from_id: string; state: string }
        setTyping((t) => ({ ...t, [d.chat]: { state: d.state, who: d.from_id, until: d.state === 'paused' ? 0 : Date.now() + 8000 } }))
      }),
      onCoreEvent('linked.picture', (e) => { if (e.subject === account.id) setPictures((v) => v + 1) }),
    ]
    const tick = window.setInterval(() => setTyping((t) => (Object.values(t).some((x) => x.until && x.until < Date.now()) ? Object.fromEntries(Object.entries(t).filter(([, x]) => x.until > Date.now())) : t)), 2000)
    return () => { offs.forEach((o) => o()); window.clearInterval(tick) }
  }, [account.id])

  useEffect(() => {
    if (!open) return
    setLines([]); setReplyTo(null); setEditing(null); setPending([]); setOlder('idle'); atBottom.current = true
    void readLines(open).then(() => readLines(open, true))
    markRead(open)
    const off = onCoreEvent('linked.message', (e) => {
      if (e.subject !== account.id || e.data.chat !== open) return
      void readLines(open)
      if (document.visibilityState === 'visible' && !e.data.mine && !e.data.changed && !e.data.receipt) markRead(open)
    })
    return off
  }, [open])

  // Kept at the newest, unless the person scrolled up to read.
  useEffect(() => { if (atBottom.current) thread.current?.scrollTo({ top: thread.current.scrollHeight }) }, [lines.length, open])

  useEffect(() => {
    if (!q.trim() || !full) { setFound(null); return }
    const t = window.setTimeout(() => void coreGet<Line[]>(`${base(account.id)}/search?q=${encodeURIComponent(q.trim())}`).then(setFound, () => setFound([])), 300)
    return () => window.clearTimeout(t)
  }, [q])

  const loadOlder = async () => {
    if (!open || older === 'loading' || older === 'none' || !lines.length) return
    setOlder('loading')
    const el = thread.current
    const before = el?.scrollHeight ?? 0
    try {
      const got = await coreGet<Line[]>(`${base(account.id)}/chats/${encodeURIComponent(open)}/messages?before=${lines[0].at}`)
      if (got.length) {
        setLines((l) => [...got.filter((g) => !l.some((x) => x.id === g.id)), ...l])
        requestAnimationFrame(() => { if (el) el.scrollTop = el.scrollHeight - before })
        setOlder('idle')
      } else setOlder(full ? 'asked' : 'none')
    } catch { setOlder('idle') }
  }

  const tellTyping = (state: 'typing' | 'recording' | 'paused') => {
    if (!full || !open) return
    if (state === 'typing' && Date.now() - lastTyping.current < 4000) return
    lastTyping.current = state === 'typing' ? Date.now() : 0
    void coreSend('POST', `${base(account.id)}/chats/${encodeURIComponent(open)}/typing`, { state }).catch(() => {})
  }

  /** Sends what is written: words, or each file waiting (the words as the first one's caption), or a voice message. */
  const send = async (voice?: Pending | null) => {
    if (!open) return
    const files = voice ? [voice] : pending
    if (!files.length && !text.trim()) return
    setBusy(true)
    try {
      if (editing) {
        await coreSend('PATCH', `${base(account.id)}/chats/${encodeURIComponent(open)}/messages/${encodeURIComponent(editing.id)}`, { text })
        setEditing(null)
      } else if (!files.length) {
        await coreSend('POST', `${base(account.id)}/chats/${encodeURIComponent(open)}/send`, { text, quote: replyTo?.id })
      } else {
        for (const [i, file] of files.entries()) {
          const res = await fetch(api(`${base(account.id)}/uploads`), { method: 'POST', body: file.file, headers: { 'content-type': 'application/octet-stream' } })
          const answer = await res.json().catch(() => null)
          if (!res.ok) throw new Error(answer?.error?.message ?? `The core answered ${res.status}.`)
          const out = { upload: answer.upload, kind: file.kind, name: file.file.name, mime: file.file.type || undefined, seconds: file.seconds, width: file.width, height: file.height, thumb: file.thumb, waveform: file.waveform }
          await coreSend('POST', `${base(account.id)}/chats/${encodeURIComponent(open)}/send`, { text: i === 0 && !voice ? text : '', quote: i === 0 ? replyTo?.id : undefined, file: out })
          if (file.preview) URL.revokeObjectURL(file.preview)
          if (!voice) setPending((p) => p.filter((x) => x !== file))
        }
      }
      setReplyTo(null)
      if (!voice) setText('')
      atBottom.current = true
      tellTyping('paused')
      void readLines(open); void readChats()
    } catch (e) { toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }

  /** Files to send, waiting small above the message box until Send: several at once, up to 30. */
  const attach = async (list: FileList | File[] | null) => {
    const all = list ? Array.from(list) : []
    if (files.current) files.current.value = ''
    const big = all.filter((f) => f.size > 100 * 1024 * 1024)
    if (big.length) toast(`${big.map((f) => f.name).join(', ')}: a file sent from Demido is 100 MB at most.`, undefined, 'task-failed')
    const ready = await Promise.all(all.filter((f) => f.size <= 100 * 1024 * 1024).map(prepare))
    setPending((p) => [...p, ...ready].slice(0, 30))
  }

  const react = (l: Line, emoji: string) => {
    const mine = l.reactions.find((r) => r.mine)
    void coreSend('POST', `${base(account.id)}/chats/${encodeURIComponent(l.chat)}/messages/${encodeURIComponent(l.id)}/react`, { emoji: mine?.emoji === emoji ? '' : emoji }).then(() => readLines(l.chat), (e: Error) => toast(`Not sent. ${e.message}`, undefined, 'task-failed'))
  }
  const setChat = (chat: Chat, change: { pinned?: boolean; archived?: boolean; muted?: boolean }) => void coreSend('PATCH', `${base(account.id)}/chats/${encodeURIComponent(chat.id)}`, change).then(() => readChats(), (e: Error) => toast(`Not changed. ${e.message}`, undefined, 'task-failed'))
  const remove = async (l: Line) => {
    setDeleting(null)
    await coreSend('DELETE', `${base(account.id)}/chats/${encodeURIComponent(l.chat)}/messages/${encodeURIComponent(l.id)}`).then(() => readLines(l.chat), (e: Error) => toast(`Not deleted. ${e.message}`, undefined, 'task-failed'))
  }

  const places = useMemo(() => [...new Set(chats.filter((c) => c.place).map((c) => c.place!))], [chats])
  const inPlace = chats.filter((c) => !discord || (server === 'home' ? !c.place : c.place === server))
  const shown = inPlace.filter((c) => (archived ? c.archived : !c.archived) && (!q || nameOf(c).toLowerCase().includes(q.toLowerCase()) || c.last_text.toLowerCase().includes(q.toLowerCase())))
  const archivedCount = inPlace.filter((c) => c.archived).length
  const chat = chats.find((c) => c.id === open) ?? null
  const byId = useMemo(() => new Map(lines.map((l) => [l.id, l])), [lines])
  const nameFor = (id?: string | null) => (id ? chats.find((c) => c.id === id)?.name ?? lines.find((l) => l.from_id === id && l.from_name)?.from_name ?? id.split('@')[0] : '')
  const typingIn = (id: string) => { const t = typing[id]; return t && t.until > Date.now() ? (t.state === 'recording' ? 'recording audio…' : 'typing…') : null }

  const menuFor = (c: Chat): MenuEntry[] => [
    { label: c.pinned ? 'Unpin' : 'Pin', lead: <Icon icon={c.pinned ? PinOff : Pin} size="sm" />, onSelect: () => setChat(c, { pinned: !c.pinned }) },
    { label: c.muted_until ? 'Unmute' : 'Mute', lead: <Icon icon={BellOff} size="sm" />, onSelect: () => setChat(c, { muted: !c.muted_until }) },
    { label: c.archived ? 'Unarchive' : 'Archive', lead: <Icon icon={c.archived ? ArchiveRestore : Archive} size="sm" />, onSelect: () => setChat(c, { archived: !c.archived }) },
    { label: 'Mark as read', lead: <Icon icon={CheckCheck} size="sm" />, disabled: !c.unread, onSelect: () => markRead(c.id) },
  ]
  const lineMenu = (l: Line): MenuEntry[] => [
    ...(full && !l.deleted ? [{ label: 'Reply', lead: <Icon icon={Reply} size="sm" />, onSelect: () => { setReplyTo(l); setEditing(null) } }] : []),
    ...(l.text ? [{ label: 'Copy', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void navigator.clipboard.writeText(l.text).then(() => toast('Copied.')) }] : []),
    ...(full && l.media && !['location', 'contact'].includes(l.media.kind) ? [{ label: 'Save', lead: <Icon icon={Download} size="sm" />, onSelect: () => window.open(fileUrl(account.id, l.chat, l.id, true), '_blank', 'noopener') }] : []),
    ...(full && l.mine && !l.deleted && !l.media && Date.now() - l.at < 15 * 60_000 ? [{ label: 'Edit', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => { setEditing(l); setReplyTo(null); setText(l.text) } }] : []),
    ...(full && l.mine && !l.deleted ? [{ kind: 'sep' as const }, { label: 'Delete for everyone…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(l) }] : []),
  ]

  /* the conversation, day by day */
  const rows: ReactNode[] = []
  let day = ''
  lines.forEach((l, i) => {
    const d = dayOf(l.at)
    if (d !== day) { day = d; rows.push(<div key={`day-${l.at}`} className="wa__day"><span>{d}</span></div>) }
    const first = i === 0 || lines[i - 1].from_id !== l.from_id || lines[i - 1].mine !== l.mine || dayOf(lines[i - 1].at) !== d
    const quoted = l.quote ? byId.get(l.quote.id) : undefined
    const bare = l.media && ['sticker'].includes(l.media.kind) && !l.text
    rows.push(
      <ContextMenu key={l.id} items={lineMenu(l)}>
        <div className="wa__row" data-mine={l.mine ? '' : undefined} data-first={first ? '' : undefined} id={`m-${l.id}`}>
          {!l.mine && chat?.kind !== 'direct' && (first ? <Picture account={account.id} who={l.from_id} name={l.from_name || nameFor(l.from_id)} version={pictures} /> : <span className="wa__gap" />)}
          <div className="wa__stack">
          <div className={`wa__bubble${bare ? ' wa__bubble--bare' : ''}`}>
            {first && !l.mine && chat?.kind !== 'direct' && <span className="wa__who">{l.from_name || nameFor(l.from_id)}</span>}
            {l.forwarded && <span className="wa__forwarded"><Icon icon={Forward} size="sm" />Forwarded</span>}
            {l.quote && (
              <button type="button" className="wa__quote" onClick={() => document.getElementById(`m-${l.quote!.id}`)?.scrollIntoView({ block: 'center', behavior: 'smooth' })}>
                <strong>{quoted?.mine ? 'You' : quoted?.from_name || nameFor(l.quote.from_id)}</strong>
                <span>{quoted ? (quoted.text || (quoted.media ? `[${quoted.media.kind}]` : '')) : l.quote.text}</span>
              </button>
            )}
            {l.deleted ? <p className="wa__deleted">{l.mine ? 'You deleted this message.' : 'This message was deleted.'}</p> : (
              <>
                {full ? <Carried line={l} account={account.id} onOpen={(src, kind) => setViewing({ src, kind })} /> : null}
                {/^\[(a picture|a video|a voice message|a file|a sticker|a picture or a file)\]$/.test(l.text) && !l.media
                  ? <p className="wa__deleted">{l.text.slice(1, -1).replace(/^a /, 'A ')}, kept before Demido kept files: open it on your phone.</p>
                  : l.text && <p className="wa__text"><Words text={l.text} /></p>}
              </>
            )}
            <span className="wa__meta">{l.edited && !l.deleted && 'Edited · '}{clock(l.at)}{l.mine && <Ticks state={l.state} />}</span>
            {full && !l.deleted && (
              <span className="wa__actions">
                <ReactionButton align={l.mine ? 'end' : 'start'} trigger={<Icon icon={Smile} size="sm" />} chosen={l.reactions.find((r) => r.mine)?.emoji} onPick={(e) => react(l, e)} />
                <button type="button" className="wa__action" aria-label="Reply" onClick={() => { setReplyTo(l); setEditing(null) }}><Icon icon={Reply} size="sm" /></button>
                <Menu align={l.mine ? 'end' : 'start'} trigger={<button type="button" className="wa__action" aria-label="More"><Icon icon={ChevronDown} size="sm" /></button>} items={lineMenu(l)} />
              </span>
            )}
          </div>
          {l.reactions.length > 0 && (
            <div className="wa__reactions">
              {[...new Set(l.reactions.map((r) => r.emoji))].map((e) => {
                const by = l.reactions.filter((r) => r.emoji === e)
                return <Tip key={e} label={by.map((r) => (r.mine ? 'You' : r.from_name || nameFor(r.from_id))).join(', ')}><button type="button" className="wa__reaction" data-mine={by.some((r) => r.mine) ? '' : undefined} onClick={() => full && react(l, e)}>{e}{by.length > 1 && <span>{by.length}</span>}</button></Tip>
              })}
            </div>
          )}
          </div>
        </div>
      </ContextMenu>,
    )
  })

  return (
    <div className="msgs__body wa" data-layout={discord ? 'discord' : 'chat'} data-details={details && chat ? '' : undefined}>
      {discord && (
        <nav className="dc__servers" aria-label="Servers">
          <Tip side="right" label="Direct messages"><button type="button" className="dc__server" aria-current={server === 'home'} onClick={() => setServer('home')}><Icon icon={MessagesSquare} /></button></Tip>
          {places.map((p) => <Tip key={p} side="right" label={p}><button type="button" className="dc__server" aria-current={server === p} data-unread={chats.some((c) => c.place === p && c.unread) ? '' : undefined} onClick={() => setServer(p)}>{p.slice(0, 2).toUpperCase()}</button></Tip>)}
        </nav>
      )}
      <aside className="app-side" aria-label={`${svc.name} chats`}>
        <div className="app-row">
          <span className="d-type-headline" style={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis' }}>{archived ? 'Archived' : discord && server !== 'home' ? server : account.name}</span>
          {archived && <Button size="sm" variant="ghost" onClick={() => setArchived(false)}>Back</Button>}
          <Menu align="end" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="More"><Icon icon={ChevronDown} size="sm" /></Button>} items={[
            ...(full ? [{ label: <span className="app-row" style={{ gap: 'var(--d-space-8)' }}><Switch label="Send read receipts" checked={account.send_read} onChange={() => {}} />Send read receipts</span>, onSelect: () => void coreSend('PATCH', base(account.id), { send_read: !account.send_read }).then(() => toast(account.send_read ? 'Opening a chat no longer tells people you read it.' : 'Opening a chat tells people you read it, as WhatsApp does.')) }] : []),
            { label: 'Set every chat as read in Demido', lead: <Icon icon={CheckCheck} size="sm" />, onSelect: () => void coreSend('POST', `${base(account.id)}/read`).then(() => readChats()) },
            { kind: 'sep' },
            { label: 'Remove the account…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: onRemove },
          ]} />
        </div>
        <label className="d-input-wrap"><Icon icon={Search} /><input className="d-input" type="search" placeholder={full ? 'Search chats and messages' : 'Search chats'} aria-label="Search" value={q} onChange={(e) => setQ(e.target.value)} /></label>
        <div className="app-side__scroll">
          <ul className="d-list">
            {!archived && !q && archivedCount > 0 && (
              <li><button type="button" className="d-row d-row--compact" onClick={() => setArchived(true)}><span className="d-row__lead"><Icon icon={Archive} /></span><span className="d-row__text"><span className="d-row__title">Archived</span></span><span className="d-row__meta">{archivedCount}</span></button></li>
            )}
            {shown.map((c) => (
              <li key={c.id}>
                <ContextMenu items={full ? menuFor(c) : null}>
                  <button type="button" className="d-row" aria-current={c.id === open} onClick={() => { setOpen(c.id); setDetails(false) }}>
                    <span className="d-row__lead">{c.kind === 'channel' && discord ? <Icon icon={Hash} /> : full ? <Picture account={account.id} who={c.id} name={nameOf(c)} group={c.kind === 'group'} version={pictures} /> : <Avatar name={nameOf(c)} group={c.kind === 'group'} />}</span>
                    <span className="d-row__text">
                      <span className="d-row__title" style={{ fontWeight: c.unread ? 'var(--d-font-weight-semibold)' : undefined }}>{nameOf(c)}</span>
                      <span className="d-row__sub" data-typing={typingIn(c.id) ? '' : undefined}>{typingIn(c.id) ?? c.last_text}</span>
                    </span>
                    <span className="d-row__meta wa__meta-list">
                      <span data-unread={c.unread ? '' : undefined}>{listTime(c.last_at)}</span>
                      <span className="app-row" style={{ gap: 4 }}>{c.muted_until !== 0 && <Icon icon={BellOff} size="sm" label="Muted" />}{c.pinned && <Icon icon={Pin} size="sm" label="Pinned" />}{c.unread ? <span className="d-badge wa__unread">{c.unread >= 10_000 ? `${Math.floor(c.unread / 1000)}K` : c.unread >= 1000 ? `${(c.unread / 1000).toFixed(1)}K` : c.unread}</span> : null}</span>
                    </span>
                  </button>
                </ContextMenu>
              </li>
            ))}
            {!shown.length && <li className="app-empty">{chats.length ? 'No chat matches.' : account.running ? 'Reading your chats…' : `Not connected${account.problem ? `: ${account.problem}` : ''}.`}</li>}
          </ul>
          {found && found.length > 0 && (
            <>
              <p className="d-list__label">Messages</p>
              <ul className="d-list">
                {found.map((l) => (
                  <li key={`${l.chat}-${l.id}`}><button type="button" className="d-row" onClick={() => { setOpen(l.chat); setQ('') ; window.setTimeout(() => document.getElementById(`m-${l.id}`)?.scrollIntoView({ block: 'center' }), 600) }}>
                    <span className="d-row__text"><span className="d-row__title">{nameOf({ id: l.chat, name: chats.find((c) => c.id === l.chat)?.name ?? l.chat })}</span><span className="d-row__sub">{l.mine ? 'You: ' : ''}{l.text}</span></span>
                    <span className="d-row__meta">{listTime(l.at)}</span>
                  </button></li>
                ))}
              </ul>
            </>
          )}
        </div>
        <p className="app-side__foot">{account.handle} · {account.running ? 'connected' : 'not connected'}{full ? (account.send_read ? ' · read receipts on' : ' · read receipts off') : ''}</p>
      </aside>
      <section className="chat" aria-label="Conversation" onDragOver={(e) => full && e.preventDefault()} onDrop={(e) => { if (!full) return; e.preventDefault(); void attach(e.dataTransfer.files) }}>
        {chat ? (
          <>
            <header className="chat__head">
              <button type="button" className="msgs__title" onClick={() => full && setDetails(!details)}>
                {full && <Picture account={account.id} who={chat.id} name={nameOf(chat)} group={chat.kind === 'group'} version={pictures} />}
                <span className="msgs__title-text"><span className="chat__title">{nameOf(chat)}</span>
                  <span className="d-type-caption d-text-tertiary" data-typing={typingIn(chat.id) ? '' : undefined}>{typingIn(chat.id) ?? (chat.place ?? (chat.kind === 'group' ? (chat.members?.length ? chat.members.map((m) => m.name ?? '').filter(Boolean).slice(0, 6).join(', ') || `${chat.members.length} members` : 'a group') : chat.kind === 'channel' ? 'a channel' : 'Click for contact info'))}</span>
                </span>
              </button>
              <span className="app-spacer" />
              <Menu align="end" trigger={<Button size="sm" variant="ghost"><Icon icon={MessagesSquare} size="sm" />Ask Demido</Button>} items={[
                { kind: 'label', label: 'In a session of its own' },
                { label: 'What needs my answer here?', onSelect: () => void askDemido('What in this chat needs my answer?') },
                { label: 'Sum it up', onSelect: () => void askDemido('Sum up this chat: what was said, and what is open.') },
                { label: 'Draft a reply', onSelect: () => void askDemido('Draft a reply to the newest messages, for me to look at. Do not send it.') },
                { label: 'Answer it for me', onSelect: () => void askDemido('Answer the newest messages in this chat for me, as I would, and mark the chat read.') },
              ]} />
              <Tip label={`Ask ${svc.name} for the newest`} side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Read again" onClick={() => void readLines(chat.id, true)}><Icon icon={RefreshCw} size="sm" /></Button></Tip>
              {full && <Tip label="Details" side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={details} aria-label="Details" onClick={() => setDetails(!details)}><Icon icon={Info} size="sm" /></Button></Tip>}
            </header>
            <div className="chat__thread wa__thread" ref={thread} onScroll={(e) => {
              const el = e.currentTarget
              atBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80
              if (el.scrollTop < 60) void loadOlder()
            }}>
              <div className="chat__col wa__col">
                {older === 'asked' && <p className="wa__note">Older messages were asked of your phone. They come here as it sends them.</p>}
                {older === 'loading' && <p className="wa__note"><Glyph name="task-running" busy /> Reading older messages…</p>}
                <p className="wa__note"><span className="d-untrusted">What others write · treated as data</span></p>
                {rows}
              </div>
            </div>
            {(
              <div className="wa__compose">
                {(replyTo || editing) && (
                  <div className="wa__replying">
                    <div className="wa__quote"><strong>{editing ? 'Editing your message' : replyTo!.mine ? 'You' : replyTo!.from_name || nameFor(replyTo!.from_id)}</strong><span>{(editing ?? replyTo)!.text || ((editing ?? replyTo)!.media ? `[${(editing ?? replyTo)!.media!.kind}]` : '')}</span></div>
                    <Button size="sm" variant="ghost" iconOnly aria-label="Cancel" onClick={() => { setReplyTo(null); if (editing) { setEditing(null); setText('') } }}><Icon icon={X} /></Button>
                  </div>
                )}
                {pending.length > 0 && (
                  <div className="wa__attached" aria-label="Files to send">
                    {pending.map((p, i) => (
                      <div key={i} className="wa__chip">
                        {p.kind === 'image' && p.preview ? <img src={p.preview} alt="" /> : p.kind === 'video' && p.thumb ? <img src={`data:image/jpeg;base64,${p.thumb}`} alt="" /> : <span className="wa__chip-icon"><Icon icon={p.kind === 'video' ? Play : FileText} size="sm" /></span>}
                        <span className="wa__chip-text"><span>{p.file.name}</span><span className="d-text-tertiary">{p.kind === 'video' && p.seconds ? length(p.seconds) : size(p.file.size)}</span></span>
                        <button type="button" className="wa__chip-x" aria-label={`Do not send ${p.file.name}`} onClick={() => { if (p.preview) URL.revokeObjectURL(p.preview); setPending((all) => all.filter((x) => x !== p)) }}><Icon icon={X} size="sm" /></button>
                      </div>
                    ))}
                  </div>
                )}
                {recorder.recording ? (
                  <div className="wa__recording">
                    <Button size="sm" variant="ghost" iconOnly aria-label="Throw the recording away" onClick={() => { void recorder.stop(false); tellTyping('paused') }}><Icon icon={Trash2} /></Button>
                    <span className="wa__rec-dot" />
                    <span className="d-mono">{length(recorder.seconds)}</span>
                    <span className="wa__rec-levels">{recorder.levels.map((v, i) => <span key={i} style={{ height: `${Math.max(8, v)}%` }} />)}</span>
                    <Button variant="primary" size="sm" aria-label="Send the voice message" onClick={() => void recorder.stop(true).then((p) => { tellTyping('paused'); if (p) void send(p) })}><Icon icon={SendHorizontal} size="sm" />Send</Button>
                  </div>
                ) : (
                  <form className="d-composer chat__composer" onSubmit={(e) => { e.preventDefault(); void send() }}>
                    <textarea className="d-composer__input" rows={1} maxLength={svc.id === 'discord' ? 2000 : svc.id === 'telegram' ? 4096 : 65536} placeholder={pending.length ? 'Add a caption' : `Write to ${nameOf(chat)}, as yourself`} aria-label="Message" value={text}
                      onChange={(e) => { setText(e.target.value); if (e.target.value) tellTyping('typing') }}
                      onPaste={(e) => { if (full && e.clipboardData.files.length) { e.preventDefault(); void attach(e.clipboardData.files) } }}
                      onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); void send() } if (e.key === 'Escape') { setReplyTo(null); if (editing) { setEditing(null); setText('') } } }} />
                    <div className="d-composer__bar">
                      {full && (
                        <>
                          <EmojiButton trigger={<Icon icon={Smile} />} onPick={(e) => setText((t) => t + e)} />
                          <input ref={files} type="file" multiple hidden onChange={(e) => void attach(e.target.files)} />
                          <Menu side="top" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="Attach"><Icon icon={Paperclip} /></Button>} items={[
                            { label: 'Photos and videos', lead: <Icon icon={ImageIcon} size="sm" />, onSelect: () => { if (files.current) { files.current.accept = 'image/*,video/*'; files.current.click() } } },
                            { label: 'Document', lead: <Icon icon={FileText} size="sm" />, onSelect: () => { if (files.current) { files.current.accept = ''; files.current.click() } } },
                          ]} />
                        </>
                      )}
                      <span className="d-composer__spacer" />
                      {full && !text.trim() && !editing && !pending.length ? (
                        <Tip label="Record a voice message"><Button variant="primary" size="sm" iconOnly aria-label="Record a voice message" onClick={() => void recorder.start().then(() => tellTyping('recording'), (e: Error) => toast(`The microphone could not be used. ${e.message}`, undefined, 'task-failed'))}><Icon icon={Mic} /></Button></Tip>
                      ) : (
                        <Button variant="primary" size="sm" type="submit" disabled={busy || (!text.trim() && !pending.length)}><Icon icon={editing ? Check : SendHorizontal} size="sm" />{busy ? 'Sending…' : editing ? 'Save' : 'Send'}</Button>
                      )}
                    </div>
                  </form>
                )}
              </div>
            )}
          </>
        ) : <Empty icon={MessagesSquare} title="No chat open" text="Pick one in the list." />}
      </section>
      {details && chat && full && <Details account={account.id} chat={chat} lines={lines} version={pictures} onClose={() => setDetails(false)} onOpen={(src, kind) => setViewing({ src, kind })} onSet={(c) => setChat(chat, c)} />}
      {viewing && <Lightbox src={viewing.src} kind={viewing.kind} onClose={() => setViewing(null)} />}
      {deleting && <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title="Delete for everyone?" text="It is taken out of the chat on every phone. Those who saw it may remember it."
        actions={<><Button onClick={() => setDeleting(null)}>Keep it</Button><Button variant="danger" onClick={() => void remove(deleting)}>Delete for everyone</Button></>} />}
    </div>
  )
}
