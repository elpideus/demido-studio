/* A mail with a layout of its own (DECISIONS Y29). The core takes every script, form and address that calls out of it, and
   the frame it is drawn in (`/mail-frame`) is a page of no address with a policy that runs only its own few lines: it can
   reach neither Demido nor the internet. What it tells this window is how tall it is, which link was pressed, which key.
   All of that is what others wrote, too: a link is opened only after it was looked at here. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { Image, ImageOff, ShieldCheck } from 'lucide-react'
import { plainColours, useChartLook, watchChartLook } from '@/data/charts'
import { coreGet } from '@/data/core'
import { openOutside } from '@/data/outside'
import { refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { About, Button, Icon, Signal, Skeleton } from '@/ui'
import { longTime, plural } from '@/ui/format'
import { DESKTOPS, isDesktops } from '@/ui/keys'
import type { Mailbox } from './mailbox'
import { treat } from './people'
import { addressOf, idOf, messagePath, nameOf, type At, type Opened } from './words'

export interface Layout { html: string; css: string; /** Pictures on the internet that are not loaded. */ away: number; sites: string[]; trackers: number; loaded: boolean; always: boolean }

/* ───────── links ───────── */

/** The part of a site's name that somebody owns: `mail.example.co.uk` is `example.co.uk`. As near as its look tells. */
function owned(host: string): string {
  const parts = host.toLowerCase().replace(/\.$/, '').split('.')
  return parts.slice(parts.length > 2 && parts.at(-1)!.length === 2 && parts.at(-2)!.length <= 3 ? -3 : -2).join('.')
}
const hostOf = (address: string) => { try { return new URL(address).hostname } catch { return null } }
/** The site a link's words name, where they are written as an address. */
function named(words: string): string | null {
  // Signs nobody sees are not read: with one of them in it, a site is still the site it looks like.
  const it = /^(?:https?:\/\/)?((?:[\p{L}\p{N}-]+\.)+\p{L}{2,})(?::\d+)?(?:[/?#]\S*)?$/iu.exec(words.replace(/[\p{Cf}\p{Default_Ignorable_Code_Point}]/gu, '').trim())
  return it ? hostOf(`https://${it[1]}`) : null
}
/** Whether a link says one site and opens another. */
export function misleads(to: string, words: string): boolean {
  const said = named(words), real = hostOf(to)
  return Boolean(said && real && owned(said) !== owned(real))
}
/** A link of a mail, pressed: people are written to; a page is opened in the person's browser, after a word of warning where
    it is not what it says it is. */
export function follow(box: Mailbox, to: string, words: string, onWrite: (to: string, subject?: string, text?: string) => void) {
  if (/^mailto:/i.test(to)) {
    const at = new URL(to), of = (name: string) => [...at.searchParams].find(([k]) => k.toLowerCase() === name)?.[1]
    let who = at.pathname
    try { who = decodeURIComponent(who) } catch { /* As it is written. */ }
    onWrite(who, of('subject'), of('body'))
  } else if (/^https?:/i.test(to)) {
    if (misleads(to, words)) box.ask({ kind: 'link', to, said: words.trim() })
    else openOutside(to)
  }
}

/* ───────── the frame ───────── */

type Said = { ready?: boolean; shown?: boolean; printed?: boolean; tall?: number; open?: string; words?: string; over?: string | null; scroll?: number; down?: boolean; key?: string; shift?: boolean; ctrl?: boolean; meta?: boolean; alt?: boolean }
/** Hears one frame, and no other. The window it is in may be one taken out of Demido. */
function hear(frame: HTMLIFrameElement, take: (m: Said) => void): () => void {
  const win = frame.ownerDocument.defaultView ?? window
  const heard = (e: MessageEvent) => { const m = (e.data as { mail?: Said } | null)?.mail; if (e.source === frame.contentWindow && m && typeof m === 'object') take(m) }
  win.addEventListener('message', heard)
  return () => win.removeEventListener('message', heard)
}
const FOLDED = { more: 'Show the earlier messages', less: 'Hide the earlier messages' }
/** No mail is drawn taller than this, in pixels: one that says so is broken, or means to be. */
const TALLEST = 60_000
/** `own`: shown in its own colours, also where Demido is dark. */
export function Frame({ html, css, own, title, onOpen }: { html: string; css: string; own: boolean; title: string; onOpen: (to: string, words: string) => void }) {
  const frame = useRef<HTMLIFrameElement>(null)
  const [ready, setReady] = useState(false)
  const [tall, setTall] = useState(120)
  const [shown, setShown] = useState(false)
  const [over, setOver] = useState<string | null>(null)
  const look = useChartLook((s) => s.look)
  const open = useRef(onOpen)
  open.current = onOpen
  useEffect(watchChartLook, [])
  useEffect(() => {
    const it = frame.current
    if (!it) return
    const page = () => it.closest<HTMLElement>('.scr__scroll')
    return hear(it, (m) => {
      if (m.ready) setReady(true)
      if (m.shown) setShown(true)
      if (typeof m.tall === 'number' && Number.isFinite(m.tall)) setTall(Math.min(TALLEST, Math.max(24, Math.ceil(m.tall))))
      if (typeof m.open === 'string') open.current(m.open, String(m.words ?? ''))
      if (m.over !== undefined) setOver(typeof m.over === 'string' ? m.over.slice(0, 500) : null)
      if (typeof m.scroll === 'number') { const on = page(); on?.scrollBy({ top: it.getBoundingClientRect().top + m.scroll - on.getBoundingClientRect().top - 12 }) }
      // A press in it is a press in this window: what is open over the page closes, and the window comes to the front.
      if (m.down) it.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true }))
      if (typeof m.key === 'string' && (m.ctrl || m.meta || m.alt)) {
        const pressed = { key: m.key, ctrlKey: Boolean(m.ctrl), metaKey: Boolean(m.meta), altKey: Boolean(m.alt), shiftKey: Boolean(m.shift) }
        if (isDesktops(pressed)) it.dispatchEvent(new KeyboardEvent('keydown', { ...pressed, bubbles: true, cancelable: true }))
      } else if (typeof m.key === 'string') {
        const on = page(), step = { ArrowUp: -56, ArrowDown: 56, PageUp: -0.9, PageDown: 0.9, ' ': m.shift ? -0.9 : 0.9, Home: -Infinity, End: Infinity }[m.key]
        if (on && step !== undefined) on.scrollTo({ top: step === -Infinity ? 0 : step === Infinity ? on.scrollHeight : on.scrollTop + (Math.abs(step) < 1 ? step * on.clientHeight : step) })
        else it.dispatchEvent(new KeyboardEvent('keydown', { key: m.key, shiftKey: Boolean(m.shift), bubbles: true, cancelable: true }))
      }
    })
  }, [])
  useEffect(() => {
    if (ready && look) frame.current?.contentWindow?.postMessage({ show: { html, css, theme: look.dark ? 'dark' : 'light', own, tones: { ink: look.text, link: plainColours()('--d-color-accent-text', look.ground), line: look.edge }, words: FOLDED, keys: DESKTOPS } }, '*')
  }, [ready, look, html, css, own])
  return (
    <div className="mail__letter" data-shown={shown ? '' : undefined}>
      <iframe ref={frame} className="mail__frame" title={title} src="/mail-frame" sandbox="allow-scripts" referrerPolicy="no-referrer" style={{ height: tall }} />
      {/* Where a link leads, said by Demido and not by the mail. */}
      {over && <p className="mail__over d-mono">{over}</p>}
    </div>
  )
}

const layoutKey = (m: At, pictures: boolean) => `email/${m.account}/layout/${idOf(m)}/${m.validity ?? 0}${pictures ? '/pictures' : ''}`
const readLayout = (m: At, pictures: boolean) => coreGet<Layout>(`${messagePath(m, '/layout')}${pictures ? '&pictures=true' : ''}`)

/** The message as it was made, with what is said about its pictures over it. `onPlain`: it is shown as text instead. */
export function Letter({ box, m, own, onWrite, onPlain }: { box: Mailbox; m: Opened; own: boolean; onWrite: (to: string, subject?: string, text?: string) => void; onPlain: () => void }) {
  const [pictures, setPictures] = useState(false)
  const [busy, setBusy] = useState(false)
  const { data, error, again } = useRead<Layout>(layoutKey(m, pictures), () => readLayout(m, pictures))
  // While its pictures are fetched it stays as it was.
  const last = useRef<Layout | undefined>(undefined)
  if (data) last.current = data
  const it = data ?? last.current, from = addressOf(m.from)
  const always = async (on: boolean) => {
    if (on) setPictures(true)
    if (!await treat(from, { pictures: on })) return
    refresh(`email/${m.account}/layout/`)
    toast(on ? `Pictures from ${from} are loaded from now on.` : `Pictures from ${from} are not loaded any more.`, { label: 'Undo', run: () => void treat(from, { pictures: !on }).then(() => { setPictures(false); refresh(`email/${m.account}/layout/`) }) }, 'task-done')
  }
  if (!it) {
    return error ? <Signal level="caution" actions={<><Button size="sm" onClick={() => void again()}>Try again</Button><Button size="sm" onClick={onPlain}>Show it as text</Button></>}>Its layout could not be shown. {error}</Signal> : <Skeleton rows={5} />
  }
  const where = it.sites.length ? ` They are at ${it.sites.slice(0, 3).join(', ')}${it.sites.length > 3 ? ` and ${it.sites.length - 3} more` : ''}.` : ''
  return (
    <>
      {it.away > 0 && !it.loaded && (
        <div className="mail__pictures">
          <Icon icon={Image} size="sm" /><span>{pictures && !data ? 'Loading the pictures…' : `${plural(it.away, 'picture')} not loaded`}</span>
          <About label="Why pictures are not loaded" side="bottom"><p>Loading them tells the sender that you opened this mail, when, and from where.{where}</p></About>
          <span className="mail__gap" />
          <Button size="sm" variant="ghost" disabled={pictures && !data} onClick={() => setPictures(true)}>{it.away === 1 ? 'Load it' : 'Load them'}</Button>
          <Button size="sm" variant="ghost" onClick={() => void always(true)}>Always from {nameOf(m.from) === from ? 'this address' : <span className="mail__pictures-who">{nameOf(m.from)}</span>}</Button>
        </div>
      )}
      {it.away > 0 && it.loaded && (
        <div className="mail__pictures">
          <Icon icon={ImageOff} size="sm" /><span>{it.away === 1 ? 'A picture could not be loaded.' : `${plural(it.away, 'picture')} could not be loaded.`}</span>
          <span className="mail__gap" />
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => { setBusy(true); void again().then(() => setBusy(false)) }}>{busy ? 'Loading…' : 'Try again'}</Button>
        </div>
      )}
      <Frame html={it.html} css={it.css} own={own} title={`The message from ${nameOf(m.from)}`} onOpen={(to, words) => follow(box, to, words, onWrite)} />
      {(it.trackers > 0 || it.always) && (
        <p className="mail__kept-out">
          {it.trackers > 0 && <><Icon icon={ShieldCheck} size="sm" /><span>{it.trackers === 1 ? 'A hidden picture that tells the sender you opened it was taken out.' : `${it.trackers} hidden pictures that tell the sender you opened it were taken out.`}</span></>}
          {it.always && <button type="button" className="app-link" onClick={() => void always(false)}>Stop loading pictures from this sender</button>}
        </p>
      )}
    </>
  )
}

/* ───────── on paper ───────── */

const plainly = (text: string) => text.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!)
/** Prints a message, as it was made or as text, in a frame of its own that nobody sees. */
export async function printMail(m: Opened, asText: boolean, doc: Document = document) {
  let html = `<pre style="font: inherit">${plainly(m.text)}</pre>`, css = ''
  if (m.layout && !asText) {
    try { ({ html, css } = await readLayout(m, false)) } catch (e) { toast(`Printed as text. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const frame = doc.createElement('iframe')
  frame.src = '/mail-frame'
  frame.setAttribute('sandbox', 'allow-scripts allow-modals')
  frame.setAttribute('aria-hidden', 'true')
  frame.tabIndex = -1
  frame.style.cssText = 'position:fixed;inset-inline-start:-9999px;width:794px;height:1123px;border:0'
  const stop = hear(frame, (said) => {
    if (said.ready) frame.contentWindow?.postMessage({ show: { html, css, theme: 'light', own: true, tones: {}, words: FOLDED } }, '*')
    if (said.shown) frame.contentWindow?.postMessage({ print: { title: m.subject.trim() || '(no subject)', lines: [`From: ${m.from}`, `To: ${m.to}`, ...(m.cc.trim() ? [`Cc: ${m.cc}`] : []), ...(m.date ? [`Sent: ${longTime(m.date)}`] : []), ...(m.files.length ? [`Files: ${m.files.join(', ')}`] : [])] } }, '*')
    if (said.printed) done()
  })
  const done = () => { stop(); frame.remove(); clearTimeout(late) }
  // A browser that never says it is done keeps no frame for ever.
  const late = setTimeout(done, 10 * 60_000)
  doc.body.append(frame)
}

/** Whether a message is drawn as it was made. */
export const useAsMade = (m: Opened | undefined, always: boolean): [boolean, (plain: boolean) => void] => {
  const [plain, setPlain] = useState<{ of: string; plain: boolean } | null>(null)
  const id = useMemo(() => (m ? idOf(m) : ''), [m])
  return [Boolean(m?.layout) && !(plain?.of === id ? plain.plain : always), (on) => setPlain({ of: id, plain: on })]
}
