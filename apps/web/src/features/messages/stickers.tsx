/* Stickers and GIFs to send, as the services' own panels offer them (DECISIONS G30). Telegram: the person's
   recent and favourite stickers and each of their sets, and their saved GIFs. WhatsApp: the stickers and GIFs
   sent and received in their chats, the newest first. Both: a sticker made from a picture (cut to 512 by 512,
   WebP, as both take one; Telegram is told it is a sticker of no set). */
import { useEffect, useRef, useState } from 'react'
import { Popover as BasePopover } from '@base-ui/react/popover'
import { Clock, ImagePlus, Star, Sticker as StickerIcon } from 'lucide-react'
import { coreGet } from '@/data/core'
import { toast } from '@/data/store'
import { Button, Glyph, Icon, Segmented } from '@/ui'
import { fileUrl, Sticker, stickerUrl, useSeen } from './carried'

export interface StickerItem { doc?: string; chat?: string; msg?: string; emoji?: string | null; format?: string | null; width?: number | null; height?: number | null }
interface StickerSet { id: string; hash?: string; title: string; count?: number; stickers: StickerItem[] | null }
export type Chosen = { sticker?: string; again?: { chat: string; id: string }; file?: File }

const base = (id: string) => `/linked/${encodeURIComponent(id)}`
const kept = new Map<string, StickerSet[]>()
const keptGifs = new Map<string, StickerItem[]>()

const srcOf = (account: string, s: StickerItem) => (s.doc ? stickerUrl(account, s.doc) : fileUrl(account, s.chat!, s.msg!))
const chosenOf = (s: StickerItem): Chosen => (s.doc ? { sticker: s.doc } : { again: { chat: s.chat!, id: s.msg! } })

/** A picture made into a sticker: fitted into 512 by 512, its edges clear, as WebP. */
async function stickerFrom(file: File): Promise<File> {
  const url = URL.createObjectURL(file)
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => { const i = new Image(); i.onload = () => resolve(i); i.onerror = () => reject(new Error('It could not be read.')); i.src = url })
    const canvas = document.createElement('canvas')
    canvas.width = 512; canvas.height = 512
    const scale = Math.min(512 / img.naturalWidth, 512 / img.naturalHeight)
    const [w, h] = [img.naturalWidth * scale, img.naturalHeight * scale]
    canvas.getContext('2d')?.drawImage(img, (512 - w) / 2, (512 - h) / 2, w, h)
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/webp', 0.85))
    if (!blob) throw new Error('This browser cannot make a WebP.')
    return new File([blob], 'sticker.webp', { type: 'image/webp' })
  } finally {
    URL.revokeObjectURL(url)
  }
}

/** A GIF in the panel: plays while the pointer is on it. */
function GifCell({ account, item, onPick }: { account: string; item: StickerItem; onPick: () => void }) {
  const [ref, seen] = useSeen<HTMLVideoElement>('80px')
  return (
    <button type="button" className="stk__gif" onClick={onPick} aria-label="Send this GIF">
      <video ref={ref} src={seen ? srcOf(account, item) : undefined} muted loop playsInline preload="metadata" onPointerEnter={(e) => void e.currentTarget.play().catch(() => {})} onPointerLeave={(e) => e.currentTarget.pause()} />
    </button>
  )
}

function Panel({ account, service, onPick }: { account: string; service: string; onPick: (c: Chosen) => void }) {
  const [tab, setTab] = useState<'stickers' | 'gifs'>('stickers')
  const [sets, setSets] = useState<StickerSet[] | null>(kept.get(account) ?? null)
  const [gifs, setGifs] = useState<StickerItem[] | null>(keptGifs.get(account) ?? null)
  const [open, setOpen] = useState<string>(kept.get(account)?.find((s) => s.stickers?.length)?.id ?? '')
  const [problem, setProblem] = useState<string | null>(null)
  const [making, setMaking] = useState(false)
  const picker = useRef<HTMLInputElement>(null)
  useEffect(() => {
    if (sets) return
    void coreGet<{ sets: StickerSet[] }>(`${base(account)}/stickers`).then((r) => {
      kept.set(account, r.sets)
      setSets(r.sets)
      setOpen(r.sets.find((s) => s.stickers?.length)?.id ?? r.sets[0]?.id ?? '')
    }, (e: Error) => setProblem(e.message))
  }, [account])
  useEffect(() => {
    if (tab !== 'gifs' || gifs) return
    void coreGet<StickerItem[]>(`${base(account)}/gifs`).then((g) => { keptGifs.set(account, g); setGifs(g) }, (e: Error) => setProblem(e.message))
  }, [tab, account])
  // A set's stickers come when it is opened.
  const set = sets?.find((s) => s.id === open)
  useEffect(() => {
    if (!set || set.stickers || !set.hash) return
    void coreGet<StickerItem[]>(`${base(account)}/stickers/sets/${encodeURIComponent(set.id)}?hash=${encodeURIComponent(set.hash)}`).then((stickers) => {
      setSets((all) => {
        const next = (all ?? []).map((s) => (s.id === set.id ? { ...s, stickers } : s))
        kept.set(account, next)
        return next
      })
    }, (e: Error) => toast(`This set could not be read. ${e.message}`, undefined, 'task-failed'))
  }, [open, sets])
  const make = async (file?: File) => {
    if (picker.current) picker.current.value = ''
    if (!file) return
    setMaking(true)
    try { onPick({ file: await stickerFrom(file) }) } catch (e) { toast(`No sticker was made. ${(e as Error).message}`, undefined, 'task-failed') }
    setMaking(false)
  }
  const cover = (s: StickerSet) => s.stickers?.[0]
  return (
    <div className="stk">
      <Segmented small value={tab} onChange={setTab} label="Stickers or GIFs" options={[{ value: 'stickers', label: 'Stickers' }, { value: 'gifs', label: 'GIFs' }]} />
      {problem && <p className="app-empty">{problem}</p>}
      {tab === 'stickers' && (
        <>
          {sets && sets.length > 1 && (
            <div className="stk__sets" role="tablist" aria-label="Sets">
              {sets.map((s) => {
                const c = cover(s)
                return (
                  <button key={s.id} type="button" role="tab" aria-selected={s.id === open} className="stk__set" title={s.title} onClick={() => setOpen(s.id)}>
                    {s.id === 'recent' ? <Icon icon={Clock} size="sm" /> : s.id === 'faved' ? <Icon icon={Star} size="sm" /> : c ? <Sticker src={srcOf(account, c)} format={c.format} emoji={c.emoji} className="stk__set-pic" hover /> : <span>{s.title.slice(0, 2)}</span>}
                  </button>
                )
              })}
            </div>
          )}
          <div className="stk__grid">
            {!sets && !problem && <p className="app-empty"><Glyph name="task-running" busy /> Reading your stickers…</p>}
            {set?.stickers?.map((s, i) => <button key={`${s.doc ?? s.msg}-${i}`} type="button" className="stk__cell" title={s.emoji ?? undefined} onClick={() => onPick(chosenOf(s))}><Sticker src={srcOf(account, s)} format={s.format} emoji={s.emoji} className="stk__pic" hover /></button>)}
            {set && !set.stickers && <p className="app-empty"><Glyph name="task-running" busy /> Reading the set…</p>}
            {set?.stickers?.length === 0 && <p className="app-empty">{service === 'whatsapp' ? 'No sticker came in your chats yet.' : 'None here yet.'}</p>}
          </div>
          {(service === 'whatsapp' || service === 'telegram') && (
            <div className="stk__foot">
              <input ref={picker} type="file" accept="image/*" hidden onChange={(e) => void make(e.target.files?.[0])} />
              <Button size="sm" variant="ghost" disabled={making} onClick={() => picker.current?.click()}><Icon icon={ImagePlus} size="sm" />{making ? 'Making it…' : 'Make a sticker from a picture'}</Button>
            </div>
          )}
        </>
      )}
      {tab === 'gifs' && (
        <div className="stk__gifs">
          {!gifs && !problem && <p className="app-empty"><Glyph name="task-running" busy /> Reading your GIFs…</p>}
          {gifs?.map((g, i) => <GifCell key={`${g.doc ?? g.msg}-${i}`} account={account} item={g} onPick={() => onPick(chosenOf(g))} />)}
          {gifs?.length === 0 && <p className="app-empty">{service === 'whatsapp' ? 'No GIF came in your chats yet.' : 'You have no saved GIFs.'}</p>}
        </div>
      )}
    </div>
  )
}

/** The stickers and GIFs button of the message box. */
export function StickerButton({ account, service, onPick }: { account: string; service: string; onPick: (c: Chosen) => void }) {
  const [open, setOpen] = useState(false)
  return (
    <BasePopover.Root open={open} onOpenChange={setOpen}>
      <BasePopover.Trigger className="d-button d-button--ghost d-button--sm d-button--icon" aria-label="Stickers and GIFs"><Icon icon={StickerIcon} /></BasePopover.Trigger>
      <BasePopover.Portal>
        <BasePopover.Positioner side="top" align="start" sideOffset={8} className="app-layer">
          <BasePopover.Popup className="d-menu app-pop stk__pop">
            <Panel account={account} service={service} onPick={(c) => { setOpen(false); onPick(c) }} />
          </BasePopover.Popup>
        </BasePopover.Positioner>
      </BasePopover.Portal>
    </BasePopover.Root>
  )
}
