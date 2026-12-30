/* Stickers and GIFs to send, as the services' own panels offer them (DECISIONS G30, G40). Telegram: the person's
   recent and favourite stickers and each of their sets, Telegram's sticker store (its featured sets and a
   search, each set added or taken away), their saved GIFs and a GIF search through Telegram's GIF bot. WhatsApp:
   the stickers and GIFs sent and received in their chats, the newest first, and a GIF search through one of the
   person's Telegram or Discord accounts (WhatsApp gives Demido none of its own), which the panel names. Discord:
   GIFs, searched as Discord's app searches them (Tenor's), trending ones before a search, and the emoji its servers have of
   their own (own-emoji.tsx), which go into the words. Telegram and
   WhatsApp: a sticker made from a picture (cut to 512 by 512, WebP, as both take one; Telegram is told it is a
   sticker of no set). Favourites (G50): a star on each sticker adds it to the person's favourites or takes it away, on
   all their devices (Telegram's by its document; WhatsApp's favourites, synced from their phone, come first and are
   sent again from their files); Telegram's GIFs are saved to their GIFs, or taken away, the same way. Telegram's
   custom emoji (G51): the person's emoji packs and the emoji store, as the sticker store; one is sent on its own, as
   Telegram's apps send one, and the panel says when the account is not Premium (Telegram then sends them only to the
   person's Saved Messages). */
import { useEffect, useRef, useState } from 'react'
import { Popover as BasePopover } from '@base-ui/react/popover'
import { Bookmark, BookmarkMinus, Check, Clock, ImagePlus, Plus, Search, ShoppingBag, Star, StarOff, Sticker as StickerIcon } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Glyph, Icon, Segmented, useLayer } from '@/ui'
import { api, fileUrl, Sticker, stickerUrl, useSeen } from './carried'
import { OwnEmojiGrid, type EmojiSet } from './own-emoji'
import type { ServerEmoji } from './servers'
import './stickers.css'

/** A sticker or a GIF in the panel: of the person's sets, seen in a chat, or found by a search (`src`: Tenor's
    file, through Discord; `via`: the account that found it, when it is not the one sending). */
export interface StickerItem { doc?: string; chat?: string; msg?: string; emoji?: string | null; format?: string | null; width?: number | null; height?: number | null; src?: string; url?: string; via?: string }
interface StickerSet { id: string; hash?: string; title: string; count?: number; stickers: StickerItem[] | null }
interface StoreSet { id: string; hash: string; title: string; count: number; installed: boolean; covers: StickerItem[] }
type GifPick = { via?: string; doc?: string; src?: string; url?: string; width?: number | null; height?: number | null }
/** `look`: how it is shown in the chat while it is on its way. */
export type Chosen = { sticker?: string; emoji?: string; again?: { chat: string; id: string }; file?: File; gif?: GifPick; look?: { src: string; gif: boolean; format?: string | null; emoji?: string | null } }

const enc = encodeURIComponent
const base = (id: string) => `/linked/${enc(id)}`
const kept = new Map<string, StickerSet[]>()
const keptGifs = new Map<string, StickerItem[]>()
const keptEmoji = new Map<string, { sets: StickerSet[]; premium: boolean }>()

/** A sticker made one of the person's favourites, or no longer, on all their devices: Telegram's by its document,
    WhatsApp's by its favourite or by a message that carries it. The panel reads the stickers again after. */
export async function faveSticker(account: string, s: { doc?: string; chat?: string; msg?: string }, on: boolean) {
  await coreSend('PUT', `${base(account)}/stickers/faved`, { doc: s.doc, chat: s.chat, msg: s.msg, on })
  kept.delete(account)
  toast(on ? 'Added to your favourite stickers.' : 'Taken out of your favourite stickers.')
}

const srcOf = (account: string, s: StickerItem) =>
  s.src ? api(`${base(s.via ?? account)}/gifs/tenor?src=${enc(s.src)}`) : s.doc ? stickerUrl(s.via ?? account, s.doc) : fileUrl(account, s.chat!, s.msg!)
const found = (s: StickerItem) => !!(s.src || s.url || s.via)
const lookOf = (account: string, s: StickerItem, gif: boolean) => ({ src: srcOf(account, s), gif, format: s.format, emoji: s.emoji })
const chosenOf = (s: StickerItem): Chosen =>
  found(s) ? { gif: { via: s.via, doc: s.doc, src: s.src, url: s.url, width: s.width, height: s.height } } : s.doc ? { sticker: s.doc } : { again: { chat: s.chat!, id: s.msg! } }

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

/** What was typed, once the hand rests. */
function useSettled(value: string, ms = 400) {
  const [settled, setSettled] = useState(value)
  useEffect(() => { const t = window.setTimeout(() => setSettled(value), ms); return () => window.clearTimeout(t) }, [value, ms])
  return settled
}

/** A GIF in the panel: plays while the pointer is on it. */
function GifCell({ account, item, onPick, save }: { account: string; item: StickerItem; onPick: () => void; save?: { saved: boolean; onSave: () => void } }) {
  const [ref, seen] = useSeen<HTMLVideoElement>('80px')
  return (
    <div className="stk__slot">
      <button type="button" className="stk__gif" onClick={onPick} aria-label="Send this GIF">
        <video ref={ref} src={seen ? srcOf(account, item) : undefined} muted loop playsInline preload="metadata" onPointerEnter={(e) => void e.currentTarget.play().catch(() => {})} onPointerLeave={(e) => e.currentTarget.pause()} />
      </button>
      {save && (
        <button type="button" className="stk__fave" aria-label={save.saved ? 'Remove from your GIFs' : 'Save to your GIFs'} title={save.saved ? 'Remove from your GIFs' : 'Save to your GIFs'} onClick={save.onSave}>
          <Icon icon={save.saved ? BookmarkMinus : Bookmark} size="sm" />
        </button>
      )}
    </div>
  )
}

/** GIFs: the person's own (Telegram's saved, WhatsApp's seen in chats), and a search. */
function Gifs({ account, service, onPick }: { account: string; service: string; onPick: (c: Chosen) => void }) {
  const [gifs, setGifs] = useState<StickerItem[] | null>(service === 'discord' ? [] : (keptGifs.get(account) ?? null))
  const [q, setQ] = useState('')
  const words = useSettled(q.trim())
  const [results, setResults] = useState<{ q: string; gifs: StickerItem[]; next: string | null; via: { service: string; name: string } | null } | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  // A search, or Discord's trending GIFs before one.
  useEffect(() => {
    if (!words && service !== 'discord') { setResults(null); setProblem(null); return }
    let gone = false
    void coreGet<{ gifs: StickerItem[]; next: string | null; via: { service: string; name: string } | null }>(`${base(account)}/gifs/search?q=${enc(words)}`).then(
      (r) => { if (!gone) { setResults({ q: words, ...r }); setProblem(null) } },
      (e: Error) => { if (!gone) { setResults(null); setProblem(e.message) } },
    )
    return () => { gone = true }
  }, [words, account])
  const more = async () => {
    if (!results?.next) return
    try {
      const r = await coreGet<{ gifs: StickerItem[]; next: string | null }>(`${base(account)}/gifs/search?q=${enc(results.q)}&next=${enc(results.next)}`)
      setResults((old) => (old ? { ...old, gifs: [...old.gifs, ...r.gifs], next: r.next } : old))
    } catch (e) { toast(`No more came. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const shown = results ? results.gifs : gifs
  // Telegram's own GIFs (saved, or found by its GIF bot for this account) are saved or taken away on all its devices.
  const savable = (g: StickerItem) => service === 'telegram' && !!g.doc && (!g.via || g.via === account)
  const save = async (g: StickerItem, on: boolean) => {
    try {
      await coreSend('PUT', `${base(account)}/gifs/saved`, { doc: g.doc, on })
      keptGifs.delete(account)
      toast(on ? 'Saved to your GIFs.' : 'Taken out of your GIFs.')
      // Read again after a save (Telegram puts it first); one taken away goes at once.
      setGifs((all) => (on ? null : (all?.filter((x) => x.doc !== g.doc) ?? null)))
    } catch (e) { toast(`Not done. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  useEffect(() => {
    if (gifs || service === 'discord') return
    void coreGet<StickerItem[]>(`${base(account)}/gifs`).then((g) => { keptGifs.set(account, g); setGifs(g) }, (e: Error) => setProblem(e.message))
  }, [gifs])
  return (
    <>
      <label className="d-input-wrap stk__search"><Icon icon={Search} /><input className="d-input" type="search" placeholder="Search GIFs" aria-label="Search GIFs" value={q} onChange={(e) => setQ(e.target.value)} /></label>
      {results?.via && <p className="stk__via">Found through your {results.via.service === 'telegram' ? 'Telegram' : 'Discord'} account, {results.via.name}: WhatsApp gives Demido no GIF search of its own.</p>}
      {problem && <p className="app-empty">{problem}</p>}
      <div className="stk__gifs">
        {!shown && !problem && <p className="app-empty"><Glyph name="task-running" busy /> Reading your GIFs…</p>}
        {shown?.map((g, i) => {
          const saved = !results || !!gifs?.some((x) => x.doc === g.doc)
          return <GifCell key={`${g.doc ?? g.src ?? g.msg}-${i}`} account={account} item={g} onPick={() => onPick({ ...chosenOf(g), look: lookOf(account, g, true) })} save={savable(g) ? { saved, onSave: () => void save(g, !saved) } : undefined} />
        })}
        {shown?.length === 0 && !problem && <p className="app-empty">{results ? 'No GIF found.' : service === 'whatsapp' ? 'No GIF came in your chats yet. Search for one above.' : service === 'discord' ? 'Search for a GIF above.' : 'You have no saved GIFs. Search for one above.'}</p>}
        {results?.next && <Button size="sm" variant="ghost" className="stk__more" onClick={() => void more()}>More</Button>}
      </div>
    </>
  )
}

/** Telegram's sticker store: the sets it features, or those a search finds; each added, taken away, or opened. */
function Store({ account, onPick, onChanged, emoji = false }: { account: string; onPick: (c: Chosen) => void; onChanged: () => void; emoji?: boolean }) {
  const pick = (s: StickerItem) => onPick({ ...(emoji ? { emoji: s.doc } : chosenOf(s)), look: lookOf(account, s, false) })
  const yours = emoji ? 'your emoji' : 'your stickers'
  const [q, setQ] = useState('')
  const words = useSettled(q.trim())
  const [sets, setSets] = useState<StoreSet[] | null>(null)
  const [open, setOpen] = useState<StoreSet | null>(null)
  const [stickers, setStickers] = useState<StickerItem[] | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
  useEffect(() => {
    setSets(null)
    void coreGet<{ sets: StoreSet[] }>(`${base(account)}/stickers/store?q=${enc(words)}${emoji ? '&emoji=true' : ''}`).then((r) => setSets(r.sets), (e: Error) => { toast(`The store could not be read. ${e.message}`, undefined, 'task-failed'); setSets([]) })
  }, [words, account, emoji])
  useEffect(() => {
    setStickers(null)
    if (!open) return
    void coreGet<StickerItem[]>(`${base(account)}/stickers/sets/${enc(open.id)}?hash=${enc(open.hash)}`).then(setStickers, () => setStickers([]))
  }, [open])
  const add = async (s: StoreSet) => {
    setBusy(s.id)
    try {
      await coreSend('PUT', `${base(account)}/stickers/sets/${enc(s.id)}`, { hash: s.hash, on: !s.installed })
      const flip = (x: StoreSet) => (x.id === s.id ? { ...x, installed: !s.installed } : x)
      setSets((all) => all?.map(flip) ?? all)
      setOpen((o) => (o ? flip(o) : o))
      kept.delete(account)
      keptEmoji.delete(account)
      onChanged()
      toast(s.installed ? `${s.title} is no longer in ${yours}.` : `${s.title} is in ${yours}, on all your devices.`)
    } catch (e) { toast(`Not done. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(null)
  }
  const addButton = (s: StoreSet) => (
    <Button size="sm" variant={s.installed ? 'ghost' : 'primary'} disabled={busy === s.id} onClick={() => void add(s)}>
      <Icon icon={s.installed ? Check : Plus} size="sm" />{s.installed ? 'Added' : 'Add'}
    </Button>
  )
  if (open) {
    return (
      <>
        <div className="stk__store-head"><Button size="sm" variant="ghost" onClick={() => setOpen(null)}>Back</Button><strong>{open.title}</strong>{addButton(open)}</div>
        <div className={emoji ? 'stk__grid stk__grid--emoji' : 'stk__grid'}>
          {!stickers && <p className="app-empty"><Glyph name="task-running" busy /> Reading the set…</p>}
          {stickers?.map((s, i) => <button key={`${s.doc}-${i}`} type="button" className="stk__cell" title={s.emoji ?? undefined} onClick={() => pick(s)}><Sticker src={srcOf(account, s)} format={s.format} emoji={s.emoji} className="stk__pic" hover /></button>)}
        </div>
      </>
    )
  }
  return (
    <>
      <label className="d-input-wrap stk__search"><Icon icon={Search} /><input className="d-input" type="search" placeholder={emoji ? "Search Telegram's emoji packs" : "Search Telegram's sticker sets"} aria-label={emoji ? 'Search emoji packs' : 'Search sticker sets'} value={q} onChange={(e) => setQ(e.target.value)} /></label>
      <ul className="stk__store">
        {!sets && <li className="app-empty"><Glyph name="task-running" busy /> Reading the store…</li>}
        {sets?.length === 0 && <li className="app-empty">{words ? 'No set found.' : 'Telegram features no sets now.'}</li>}
        {sets?.map((s) => (
          <li key={s.id} className="stk__store-set">
            <button type="button" className="stk__store-open" onClick={() => setOpen(s)}>
              <span className="stk__store-title"><strong>{s.title}</strong><span className="d-text-tertiary">{s.count} {emoji ? 'emoji' : 'stickers'}</span></span>
              <span className="stk__store-covers">{s.covers.slice(0, 5).map((c, i) => <Sticker key={`${c.doc}-${i}`} src={srcOf(account, c)} format={c.format} emoji={c.emoji} className="stk__store-pic" />)}</span>
            </button>
            {addButton(s)}
          </li>
        ))}
      </ul>
    </>
  )
}

/** Telegram's custom emoji: the person's packs and the emoji store; one is sent on its own. */
function Emoji({ account, onPick }: { account: string; onPick: (c: Chosen) => void }) {
  const [packs, setPacks] = useState<{ sets: StickerSet[]; premium: boolean } | null>(keptEmoji.get(account) ?? null)
  const [open, setOpen] = useState<string>(keptEmoji.get(account)?.sets[0]?.id ?? '')
  const [problem, setProblem] = useState<string | null>(null)
  useEffect(() => {
    if (packs) return
    void coreGet<{ sets: StickerSet[]; premium: boolean }>(`${base(account)}/emoji/sets`).then((r) => {
      keptEmoji.set(account, r)
      setPacks(r)
      setOpen((o) => (o === 'store' || r.sets.some((s) => s.id === o) ? o : (r.sets[0]?.id ?? 'store')))
    }, (e: Error) => setProblem(e.message))
  }, [packs])
  // A pack's emoji come when it is opened.
  const set = packs?.sets.find((s) => s.id === open)
  useEffect(() => {
    if (!set || set.stickers || !set.hash) return
    void coreGet<StickerItem[]>(`${base(account)}/stickers/sets/${enc(set.id)}?hash=${enc(set.hash)}`).then((stickers) => {
      setPacks((all) => {
        if (!all) return all
        const next = { ...all, sets: all.sets.map((s) => (s.id === set.id ? { ...s, stickers } : s)) }
        keptEmoji.set(account, next)
        return next
      })
    }, (e: Error) => toast(`This pack could not be read. ${e.message}`, undefined, 'task-failed'))
  }, [open, packs])
  const store = open === 'store'
  return (
    <>
      {packs && !packs.premium && <p className="stk__via">Telegram sends custom emoji from Premium accounts. Without Premium, they go only to your Saved Messages.</p>}
      {problem && <p className="app-empty">{problem}</p>}
      {packs && (
        <div className="stk__sets" role="tablist" aria-label="Emoji packs">
          {packs.sets.map((s) => {
            const c = s.stickers?.[0]
            return (
              <button key={s.id} type="button" role="tab" aria-selected={s.id === open} className="stk__set" title={s.title} onClick={() => setOpen(s.id)}>
                {c ? <Sticker src={srcOf(account, c)} format={c.format} emoji={c.emoji} className="stk__set-pic" hover /> : <span>{s.title.slice(0, 2)}</span>}
              </button>
            )
          })}
          <button type="button" role="tab" aria-selected={store} className="stk__set" title="Emoji store" aria-label="Emoji store" onClick={() => setOpen('store')}><Icon icon={ShoppingBag} size="sm" /></button>
        </div>
      )}
      {store ? <Store account={account} emoji onPick={onPick} onChanged={() => setPacks(null)} /> : (
        <div className="stk__grid stk__grid--emoji">
          {!packs && !problem && <p className="app-empty"><Glyph name="task-running" busy /> Reading your emoji…</p>}
          {set?.stickers?.map((s, i) => <button key={`${s.doc}-${i}`} type="button" className="stk__cell" title={s.emoji ?? undefined} onClick={() => onPick({ emoji: s.doc, look: lookOf(account, s, false) })}><Sticker src={srcOf(account, s)} format={s.format} emoji={s.emoji} className="stk__pic" hover /></button>)}
          {set && !set.stickers && <p className="app-empty"><Glyph name="task-running" busy /> Reading the pack…</p>}
          {packs?.sets.length === 0 && <p className="app-empty">You have no emoji packs. The store has some.</p>}
        </div>
      )}
    </>
  )
}

function Panel({ account, service, own, onPick, onOwn }: { account: string; service: string; own: EmojiSet[]; onPick: (c: Chosen) => void; onOwn: (e: ServerEmoji) => void }) {
  const [tab, setTab] = useState<'stickers' | 'emoji' | 'gifs'>(service === 'discord' ? (own.length ? 'emoji' : 'gifs') : 'stickers')
  const [sets, setSets] = useState<StickerSet[] | null>(kept.get(account) ?? null)
  const [open, setOpen] = useState<string>(kept.get(account)?.find((s) => s.stickers?.length)?.id ?? '')
  const [problem, setProblem] = useState<string | null>(null)
  const [making, setMaking] = useState(false)
  const picker = useRef<HTMLInputElement>(null)
  useEffect(() => {
    if (sets || service === 'discord') return
    void coreGet<{ sets: StickerSet[] }>(`${base(account)}/stickers`).then((r) => {
      kept.set(account, r.sets)
      setSets(r.sets)
      setOpen((o) => (o === 'store' || r.sets.some((s) => s.id === o) ? o : (r.sets.find((s) => s.stickers?.length)?.id ?? r.sets[0]?.id ?? '')))
    }, (e: Error) => setProblem(e.message))
  }, [account, sets])
  // A set's stickers come when it is opened.
  const set = sets?.find((s) => s.id === open)
  useEffect(() => {
    if (!set || set.stickers || !set.hash) return
    void coreGet<StickerItem[]>(`${base(account)}/stickers/sets/${enc(set.id)}?hash=${enc(set.hash)}`).then((stickers) => {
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
  // Each sticker can be made a favourite, or taken out of the favourites: WhatsApp's any, Telegram's of its sets.
  const faveable = (s: StickerItem) => service === 'whatsapp' || (service === 'telegram' && !!s.doc)
  const fave = async (s: StickerItem, on: boolean) => {
    try { await faveSticker(account, s.doc ? { doc: s.doc } : { chat: s.chat, msg: s.msg }, on); setSets(null) } catch (e) { toast(`Not done. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const store = open === 'store'
  return (
    <div className="stk">
      {(service !== 'discord' || own.length > 0) && (
        <Segmented small value={tab} onChange={setTab} label={service === 'discord' ? 'Emoji or GIFs' : 'Stickers, emoji or GIFs'}
          options={[...(service !== 'discord' ? [{ value: 'stickers' as const, label: 'Stickers' }] : []), ...(service !== 'whatsapp' ? [{ value: 'emoji' as const, label: 'Emoji' }] : []), { value: 'gifs', label: 'GIFs' }]} />
      )}
      {problem && tab === 'stickers' && <p className="app-empty">{problem}</p>}
      {tab === 'stickers' && (
        <>
          {(sets || store) && ((sets?.length ?? 0) > 1 || service === 'telegram') && (
            <div className="stk__sets" role="tablist" aria-label="Sets">
              {sets?.map((s) => {
                const c = cover(s)
                return (
                  <button key={s.id} type="button" role="tab" aria-selected={s.id === open} className="stk__set" title={s.title} onClick={() => setOpen(s.id)}>
                    {s.id === 'recent' ? <Icon icon={Clock} size="sm" /> : s.id === 'faved' ? <Icon icon={Star} size="sm" /> : c ? <Sticker src={srcOf(account, c)} format={c.format} emoji={c.emoji} className="stk__set-pic" hover /> : <span>{s.title.slice(0, 2)}</span>}
                  </button>
                )
              })}
              {service === 'telegram' && <button type="button" role="tab" aria-selected={store} className="stk__set" title="Sticker store" aria-label="Sticker store" onClick={() => setOpen('store')}><Icon icon={ShoppingBag} size="sm" /></button>}
            </div>
          )}
          {store ? <Store account={account} onPick={onPick} onChanged={() => setSets(null)} /> : (
            <div className="stk__grid">
              {!sets && !problem && <p className="app-empty"><Glyph name="task-running" busy /> Reading your stickers…</p>}
              {set?.stickers?.map((s, i) => {
                const faved = set.id === 'faved'
                return (
                  <div key={`${s.doc ?? s.msg}-${i}`} className="stk__slot">
                    <button type="button" className="stk__cell" title={s.emoji ?? undefined} onClick={() => onPick({ ...chosenOf(s), look: lookOf(account, s, false) })}><Sticker src={srcOf(account, s)} format={s.format} emoji={s.emoji} className="stk__pic" hover /></button>
                    {faveable(s) && (
                      <button type="button" className="stk__fave" aria-label={faved ? 'Take out of favourites' : 'Add to favourites'} title={faved ? 'Take out of favourites' : 'Add to favourites'} onClick={() => void fave(s, !faved)}>
                        <Icon icon={faved ? StarOff : Star} size="sm" />
                      </button>
                    )}
                  </div>
                )
              })}
              {set && !set.stickers && <p className="app-empty"><Glyph name="task-running" busy /> Reading the set…</p>}
              {set?.stickers?.length === 0 && <p className="app-empty">{set.id === 'faved' ? 'No favourite stickers yet. The star on a sticker adds it.' : service === 'whatsapp' ? 'No sticker came in your chats yet.' : 'None here yet.'}</p>}
            </div>
          )}
          {(service === 'whatsapp' || service === 'telegram') && !store && (
            <div className="stk__foot">
              <input ref={picker} type="file" accept="image/*" hidden onChange={(e) => void make(e.target.files?.[0])} />
              <Button size="sm" variant="ghost" disabled={making} onClick={() => picker.current?.click()}><Icon icon={ImagePlus} size="sm" />{making ? 'Making it…' : 'Make a sticker from a picture'}</Button>
            </div>
          )}
        </>
      )}
      {tab === 'emoji' && (service === 'discord' ? <OwnEmojiGrid sets={own} onPick={onOwn} /> : <Emoji account={account} onPick={onPick} />)}
      {tab === 'gifs' && <Gifs account={account} service={service} onPick={onPick} />}
    </div>
  )
}

/** The stickers and GIFs button of the message box. Discord: GIFs, and the servers' own emoji (`own`), which `onOwn` puts
    into the words. */
export function StickerButton({ account, service, own, onPick, onOwn }: { account: string; service: string; own: EmojiSet[]; onPick: (c: Chosen) => void; onOwn: (e: ServerEmoji) => void }) {
  const layer = useLayer()
  const [open, setOpen] = useState(false)
  const label = service === 'discord' ? (own.length ? 'Server emoji and GIFs' : 'GIFs') : 'Stickers and GIFs'
  return (
    <BasePopover.Root open={open} onOpenChange={setOpen}>
      <BasePopover.Trigger className="d-button d-button--ghost d-button--sm d-button--icon" aria-label={label}><Icon icon={StickerIcon} /></BasePopover.Trigger>
      <BasePopover.Portal container={layer}>
        <BasePopover.Positioner side="top" align="start" sideOffset={8} className="app-layer">
          <BasePopover.Popup className="d-menu app-pop stk__pop">
            <Panel account={account} service={service} own={own} onPick={(c) => { setOpen(false); onPick(c) }} onOwn={onOwn} />
          </BasePopover.Popup>
        </BasePopover.Positioner>
      </BasePopover.Portal>
    </BasePopover.Root>
  )
}
