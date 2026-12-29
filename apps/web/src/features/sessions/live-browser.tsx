/* A session's browser, live (DECISIONS Z12 to Z16): Demido's own headless browser, drawn here as it draws the
   page, and used from here as a browser is: tabs, back, forward, reload, an address, the mouse and the keys. The
   model's tools act on the tab in front, so what it does is seen as it happens.

   Marks: point at something, draw round it, box it, or leave a note; each is described by the page itself (what
   it is, its words, where it leads, a selector to find it again) and sent to the message box as words, for the
   model, which reads text and not pictures.

   The rest of a browser's hands (DECISIONS Z23): files given to a page (where it asks, or dropped on it) and what it
   downloads, the right-click menu, copying out, typing with an input method, a finger, zoom, finding in the page,
   a tab's history; and turns, so that the person and the model never act on a page at once. */
import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, ArrowRight, Check, ChevronDown, ChevronUp, ClipboardPaste, Copy, Download, ExternalLink, FileUp, Globe, Hand, Image as ImageIcon, Link, Maximize2, MessageSquarePlus, MessagesSquare, Minimize2, MousePointer2, Pencil, Plus, RotateCw, Search, ShieldQuestion, Square, SquareDashedMousePointer, TextSelect, Trash2, Type, X } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { toast } from '@/data/toasts'
import { downloadUrl, forgetDownload, isPerson, keepUpload, liveOf, nameOf, readDownloads, readProfiles, sessionProfile, useBrowser, useProfileIn, type Download as Downloaded } from '@/data/browser'
import { Button, ContextMenu, Glyph, Icon, MenuAt, Tip, cx, useOwnDocument, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { insert } from './draft'
import { openOutside } from '@/data/outside'

interface Meta { deviceWidth: number; deviceHeight: number; offsetTop: number; pageScaleFactor: number; scrollOffsetX: number; scrollOffsetY: number }
interface TabFacts { id: string; address: string; title: string }
interface Described { tag: string; role: string | null; label: string | null; text: string; href: string | null; selector: string; box: [number, number, number, number] }
type Tool = 'browse' | 'pick' | 'pen' | 'box' | 'note'
/** A mark, where it is on the page (scroll included), and what the page says is there. */
interface Mark { n: number; kind: Exclude<Tool, 'browse'>; box: [number, number, number, number]; path?: [number, number][]; note?: string; element: Described | null }

const host = (address: string) => { try { return new URL(address).host } catch { return address } }
const blank = (address: string) => !address || address === 'about:blank'
const modifiers = (e: { altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }) => (e.altKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.metaKey ? 4 : 0) | (e.shiftKey ? 8 : 0)

const NAMES: Record<string, string> = {
  p: 'paragraph', a: 'link', img: 'picture', svg: 'picture', picture: 'picture', video: 'video', canvas: 'drawing', button: 'button',
  input: 'field', textarea: 'field', select: 'choice', label: 'label', form: 'form', li: 'list item', ul: 'list', ol: 'list',
  table: 'table', tr: 'table row', td: 'table cell', th: 'table heading', figure: 'figure', nav: 'menu', header: 'top of the page',
  footer: 'foot of the page', article: 'article', main: 'main part', aside: 'side part', code: 'code', pre: 'code', span: 'text',
}

/** An element, in a few words a model can find it by. */
function words(el: Described | null): string {
  if (!el) return 'nothing there'
  const what = el.role && el.role !== 'generic' ? el.role : /^h[1-6]$/.test(el.tag) ? 'heading' : NAMES[el.tag] ?? 'part of the page'
  const said = el.label || el.text
  return `the ${what}${said ? ` "${said.length > 120 ? `${said.slice(0, 120)}…` : said}"` : ''}${el.href ? ` → ${el.href}` : ''} (\`${el.selector}\`)`
}

function asText(marks: Mark[], tab: TabFacts | undefined): string {
  const lead = { pick: 'Pointed at', pen: 'Drawn round', box: 'Boxed', note: 'A note' } as const
  const lines = marks.map((m) => `${m.n}. ${m.kind === 'note' ? `A note, "${m.note ?? ''}", on` : lead[m.kind]} ${words(m.element)}`)
  return `On ${tab?.title ? `"${tab.title}"` : 'the page'} (${tab?.address ?? ''}), I marked:\n${lines.join('\n')}`
}

/** What the model is doing with the page, in words. */
const ACTS: Record<string, string> = { open_page: 'opening a page', press: 'pressing', type_text: 'typing', run_script: 'running a script' }
interface Turn { held: boolean; acting: string | null; waiting: boolean }
/** What a right-click lands on, as the page says (DECISIONS Z23). */
interface There { link: string | null; linkWords: string | null; picture: string | null; chosen: string; editable: boolean }

const sizeOf = (n: number) => (n < 1e3 ? `${n} bytes` : n < 1e6 ? `${(n / 1e3).toFixed(1)} kB` : n < 1e9 ? `${(n / 1e6).toFixed(1)} MB` : `${(n / 1e9).toFixed(1)} GB`)
const shortened = (s: string, n = 30) => (s.length > n ? `${s.slice(0, n)}…` : s)

const TOOLS: { tool: Tool; icon: typeof Pencil; label: string }[] = [
  { tool: 'browse', icon: MousePointer2, label: 'Use the page' },
  { tool: 'pick', icon: SquareDashedMousePointer, label: 'Point at something' },
  { tool: 'pen', icon: Pencil, label: 'Draw round it' },
  { tool: 'box', icon: Square, label: 'Box it' },
  { tool: 'note', icon: Type, label: 'A note' },
]

/** A place of Demido's browser, live: a session's tabs (`session` its id), or the person's own (`person:` and a set of
    sign-ins, DECISIONS Z21). `bare`: in the Browser window, which lists the tabs itself. */
export function LiveBrowser({ session, wide, onWide, onClose, leaving, resume, bare, onAsk, asking }: { session: string; wide: boolean; onWide: () => void; onClose: () => void; leaving?: boolean; resume?: string; bare?: boolean; onAsk?: () => void; asking?: boolean }) {
  const own = isPerson(session)
  const profiles = useBrowser((s) => s.profiles)
  const [profile, setProfile] = useState<string | null>(own ? session.slice(7) : null)
  useEffect(() => { if (!profiles) void readProfiles() }, [profiles])
  useEffect(() => { if (!own) sessionProfile(session).then((p) => setProfile(p.profile), () => {}) }, [session, own])
  const changeProfile = async (to: string) => {
    try {
      const got = await useProfileIn(session, to)
      setProfile(got.profile)
      toast(to === 'private' ? 'This session\'s browser is Private now: nothing of yours in it.' : `This session's browser uses your sign-ins in ${nameOf(profiles, to)} now.`, undefined, 'task-done')
    } catch (e) {
      toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const socket = useRef<WebSocket | null>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const view = useRef<HTMLDivElement>(null)
  const addressBox = useRef<HTMLInputElement>(null)
  const meta = useRef<Meta | null>(null)
  const [scroll, setScroll] = useState<[number, number]>([0, 0])
  const [state, setState] = useState<'connecting' | 'open' | 'closed' | 'none'>('connecting')
  const [problem, setProblem] = useState<string | null>(null)
  const [tabs, setTabs] = useState<TabFacts[]>([])
  const [front, setFront] = useState<string | null>(null)
  const [address, setAddress] = useState('')
  const [editing, setEditing] = useState(false)
  const [password, setPassword] = useState(false)
  const [pageCursor, setPageCursor] = useState('default')
  const [tool, setTool] = useState<Tool>('browse')
  const [marks, setMarks] = useState<Mark[]>([])
  const [hover, setHover] = useState<[number, number, number, number] | null>(null)
  const [drawing, setDrawing] = useState<{ from: [number, number]; to: [number, number]; path: [number, number][] } | null>(null)
  const [noting, setNoting] = useState<{ at: [number, number]; element: Described | null } | null>(null)
  const [round, setRound] = useState(0)
  const asks = useRef(new Map<number, (d: Described | null) => void>())
  const nextAsk = useRef(1)
  // The rest of a browser's hands (Z23).
  const [turn, setTurn] = useState<Turn>({ held: false, acting: null, waiting: false })
  const [asksFiles, setAsksFiles] = useState<string | null>(null)
  // The sites the page of a session's server wants to load from, which only the person lets it (T34).
  const [wants, setWants] = useState<string[]>([])
  const [downloads, setDownloads] = useState<Downloaded[]>([])
  const [zoom, setZoom] = useState(1)
  const [finding, setFinding] = useState<{ text: string; count: number; at: number } | null>(null)
  const [menu, setMenu] = useState<{ x: number; y: number; items: MenuEntry[] } | null>(null)
  const lastRight = useRef({ x: 0, y: 0 })
  const historyAt = useRef({ x: 0, y: 0 })
  const keys = useRef<HTMLTextAreaElement>(null)
  const filePick = useRef<HTMLInputElement>(null)
  const touches = useRef(new Map<number, [number, number]>())
  // What the socket says that is answered with what this render knows (the newest functions, not the first).
  const heard = useRef<(said: Record<string, unknown>) => void>(() => {})
  // Where the model last was, to go back to when the session's browser comes up empty (it closes when idle).
  const resumeAt = useRef(resume)
  useEffect(() => { resumeAt.current = resume }, [resume])
  const tab = tabs.find((t) => t.id === front)

  const send = (message: object) => { if (socket.current?.readyState === WebSocket.OPEN) socket.current.send(JSON.stringify(message)) }
  const describe = (x: number, y: number, w = 0, h = 0, ask?: number) => new Promise<Described | null>((done) => {
    const id = ask ?? nextAsk.current++
    asks.current.set(id, done)
    send({ type: 'describe', x, y, w, h, ask: id })
    setTimeout(() => { if (asks.current.delete(id)) done(null) }, 4000)
  })

  // The socket: the page's pictures, the tabs, and what the browser says.
  useEffect(() => {
    setState('connecting')
    setProblem(null)
    const ws = new WebSocket(liveOf(session))
    socket.current = ws
    ws.onopen = () => { setState('open'); sizeNow() }
    ws.onclose = () => setState((s) => (s === 'none' ? 'none' : 'closed'))
    ws.onmessage = async (event) => {
      const said = JSON.parse(event.data as string)
      if (said.type === 'frame') {
        meta.current = said.meta
        setScroll([said.meta.scrollOffsetX ?? 0, said.meta.scrollOffsetY ?? 0])
        const bytes = Uint8Array.from(atob(said.data), (c) => c.charCodeAt(0))
        const picture = await createImageBitmap(new Blob([bytes], { type: 'image/jpeg' }))
        const c = canvas.current
        if (!c) return
        if (c.width !== picture.width || c.height !== picture.height) { c.width = picture.width; c.height = picture.height }
        c.getContext('2d')?.drawImage(picture, 0, 0)
        picture.close()
      } else if (said.type === 'tabs') {
        setTabs(said.tabs)
        setFront(said.front)
        const only = said.tabs.length === 1 ? (said.tabs[0] as TabFacts) : null
        if (resumeAt.current && only && blank(only.address)) { send({ type: 'go', address: resumeAt.current }) }
        resumeAt.current = undefined
      } else if (said.type === 'problem') {
        if (/not downloaded/i.test(said.message)) setState('none')
        setProblem(said.message)
      } else if (said.type === 'cursor') {
        setPageCursor(String(said.cursor))
      } else if (said.type === 'focus') {
        setPassword(Boolean(said.password))
      } else if (said.type === 'dialog') {
        toast(`The page said: ${said.message}`)
      } else if (said.type === 'described') {
        const done = asks.current.get(said.ask)
        if (done) { asks.current.delete(said.ask); done(said.element) }
      } else {
        heard.current(said)
      }
    }
    return () => { ws.close(); socket.current = null }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [session, round])

  const page = useOwnDocument()
  // Watching is a word too: the core lets a quiet view go after two minutes, and a view shown again comes back.
  useEffect(() => {
    const here = setInterval(() => { if (page.visibilityState === 'visible') send({ type: 'here' }) }, 30_000)
    const back = () => { if (page.visibilityState === 'visible' && socket.current?.readyState !== WebSocket.OPEN) setRound((r) => r + 1) }
    page.addEventListener('visibilitychange', back)
    return () => { clearInterval(here); page.removeEventListener('visibilitychange', back) }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [page])

  // The page is laid out at the size it is shown at.
  const sizeNow = () => {
    const el = view.current
    if (!el) return
    const r = el.getBoundingClientRect()
    send({ type: 'size', width: Math.round(r.width), height: Math.round(r.height), scale: Math.min(window.devicePixelRatio || 1, 2) })
  }
  useEffect(() => {
    const el = view.current
    if (!el) return
    let wait: ReturnType<typeof setTimeout> | undefined
    const seen = new ResizeObserver(() => { clearTimeout(wait); wait = setTimeout(sizeNow, 150) })
    seen.observe(el)
    return () => { seen.disconnect(); clearTimeout(wait) }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  useEffect(() => { if (!editing) setAddress(tab && !blank(tab.address) ? tab.address : '') }, [tab?.address, editing])
  // Marks are of one page: another page, or another tab, starts with none.
  useEffect(() => { setMarks([]); setHover(null) }, [tab?.address, front])

  /** A point on the view, in the page's own pixels. */
  const at = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = canvas.current!.getBoundingClientRect()
    const m = meta.current
    return [((e.clientX - r.left) / r.width) * (m?.deviceWidth ?? r.width), ((e.clientY - r.top) / r.height) * (m?.deviceHeight ?? r.height)]
  }
  const mouse = (event: string, e: React.MouseEvent | React.WheelEvent, extra: object = {}) => {
    const [x, y] = at(e)
    send({ type: 'mouse', event, x, y, button: ['left', 'middle', 'right'][(e as React.MouseEvent).button] ?? 'none', buttons: (e as React.MouseEvent).buttons, clickCount: (e as React.MouseEvent).detail || 1, modifiers: modifiers(e), ...extra })
  }
  const moving = useRef(false)
  const lastHover = useRef(0)
  const add = (m: Omit<Mark, 'n'>) => setMarks((all) => [...all, { ...m, n: (all.at(-1)?.n ?? 0) + 1 }])
  const toPage = ([x, y]: [number, number]): [number, number] => [x + scroll[0], y + scroll[1]]

  const down = (e: React.MouseEvent) => {
    keys.current?.focus({ preventScroll: true })
    if (tool === 'browse') return mouse('mousePressed', e)
    if (tool === 'pen' || tool === 'box') { const p = at(e); setDrawing({ from: p, to: p, path: [p] }) }
  }
  const move = (e: React.MouseEvent) => {
    if (tool === 'browse') {
      if (moving.current) return
      moving.current = true
      requestAnimationFrame(() => { moving.current = false; mouse('mouseMoved', e, { button: e.buttons ? 'left' : 'none' }) })
      return
    }
    if (drawing) { const p = at(e); setDrawing({ ...drawing, to: p, path: [...drawing.path, p] }); return }
    if (tool === 'pick' || tool === 'note') {
      const now = Date.now()
      if (now - lastHover.current < 120) return
      lastHover.current = now
      const [x, y] = at(e)
      void describe(x, y).then((d) => setHover(d ? d.box : null))
    }
  }
  const up = async (e: React.MouseEvent) => {
    if (e.button === 2) lastRight.current = { x: e.clientX, y: e.clientY }
    if (tool === 'browse') {
      // Where the pointer let go, as a move first: a quick drag can end before its last move went (they go a frame
      // at a time), and a selection reaches only as far as the page heard the pointer go.
      if (e.button === 0) mouse('mouseMoved', e, { button: 'left', buttons: 1 })
      return mouse('mouseReleased', e)
    }
    const [x, y] = at(e)
    if (tool === 'pick') { const d = await describe(x, y); if (d) add({ kind: 'pick', box: [d.box[0] + scroll[0], d.box[1] + scroll[1], d.box[2], d.box[3]], element: d }) }
    if (tool === 'note') { const d = await describe(x, y); setNoting({ at: toPage([x, y]), element: d }) }
    if ((tool === 'pen' || tool === 'box') && drawing) {
      const xs = drawing.path.map((p) => p[0]).concat(drawing.to[0]); const ys = drawing.path.map((p) => p[1]).concat(drawing.to[1])
      const box: [number, number, number, number] = [Math.min(...xs), Math.min(...ys), Math.max(...xs) - Math.min(...xs), Math.max(...ys) - Math.min(...ys)]
      setDrawing(null)
      if (box[2] < 4 && box[3] < 4) return
      const d = await describe(box[0], box[1], box[2], box[3])
      add({ kind: tool, box: [box[0] + scroll[0], box[1] + scroll[1], box[2], box[3]], path: tool === 'pen' ? drawing.path.map(toPage) : undefined, element: d })
    }
  }
  const key = (e: React.KeyboardEvent, kind: 'down' | 'up') => {
    if (tool !== 'browse') return
    // Words an input method is putting together: the box below hears them, and they go as they are written.
    if (e.nativeEvent.isComposing || e.keyCode === 229) return
    const k = e.key.toLowerCase()
    const command = e.ctrlKey || e.metaKey
    // Pasting goes as the paste itself; copying, finding and zooming are the window's, as in a browser.
    if (command && ['v', 'c', 'x', 'f', '=', '+', '-', '0'].includes(k)) {
      if (k === 'v') return
      e.preventDefault()
      if (kind === 'up') return
      if (k === 'c' || k === 'x') send({ type: 'copy', cut: k === 'x' })
      else if (k === 'f') setFinding((f) => f ?? { text: '', count: 0, at: 0 })
      else send({ type: 'zoom', by: k === '0' ? 0 : k === '-' ? -1 : 1 })
      return
    }
    e.preventDefault()
    const base = { type: 'key', key: e.key, code: e.code, keyCode: e.keyCode, modifiers: modifiers(e) }
    if (kind === 'up') return send({ ...base, event: 'keyUp' })
    const printable = e.key.length === 1 && !e.ctrlKey && !e.metaKey
    send(printable ? { ...base, event: 'keyDown', text: e.key } : e.key === 'Enter' ? { ...base, event: 'keyDown', text: '\r' } : { ...base, event: 'rawKeyDown' })
  }

  // ── the rest of a browser's hands (Z23) ──
  /** Files for the page: for what it asked (no point), or dropped on it at a point. */
  const giveFiles = async (files: File[], point?: [number, number]) => {
    if (files.length === 0) return
    try {
      toast(files.length === 1 ? `Giving the page ${files[0].name}…` : `Giving the page ${files.length} files…`)
      const ids = await Promise.all(files.map((f) => keepUpload(session, f)))
      send(point ? { type: 'giveFiles', ids, x: point[0], y: point[1] } : { type: 'giveFiles', ids })
      if (!point) setAsksFiles(null)
    } catch (e) {
      toast(`Not given to the page. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  const mayLoad = (yes: boolean) => { send({ type: 'mayLoad', hosts: wants, yes }); setWants([]) }
  const noFiles = () => { send({ type: 'noFiles' }); setAsksFiles(null) }
  const keyCombo = (key: string, code: string, keyCode: number) => {
    send({ type: 'key', event: 'rawKeyDown', key, code, keyCode, modifiers: 2 })
    send({ type: 'key', event: 'keyUp', key, code, keyCode, modifiers: 2 })
  }
  const pasteIn = async () => {
    try {
      const text = await navigator.clipboard.readText()
      if (text) send({ type: 'text', text })
    } catch {
      toast('Paste with Ctrl+V: this browser does not let Demido read your clipboard from a menu.')
    }
  }
  /** Demido's own menu, of what a right-click landed on, where the page left it to the browser. */
  const pageMenu = (there: There) => {
    const items: MenuEntry[] = []
    if (there.link) {
      const link = there.link
      items.push(
        { label: 'Open the link in a new tab', lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => send({ type: 'newTab', address: link }) },
        { label: 'Copy the link’s address', lead: <Icon icon={Link} size="sm" />, onSelect: () => void copyText(link) },
      )
    }
    if (there.picture && /^https?:/.test(there.picture)) {
      const picture = there.picture
      items.push(
        { label: 'Open the picture in a new tab', lead: <Icon icon={ImageIcon} size="sm" />, onSelect: () => send({ type: 'newTab', address: picture }) },
        { label: 'Copy the picture’s address', lead: <Icon icon={Link} size="sm" />, onSelect: () => void copyText(picture) },
      )
    }
    if (there.chosen.trim()) {
      const chosen = there.chosen.trim()
      if (items.length) items.push({ kind: 'sep' })
      items.push(
        { label: 'Copy', hint: 'Ctrl+C', lead: <Icon icon={Copy} size="sm" />, onSelect: () => send({ type: 'copy' }) },
        { label: `Search for “${shortened(chosen.replace(/\s+/g, ' '))}”`, lead: <Icon icon={Search} size="sm" />, onSelect: () => send({ type: 'newTab', address: chosen.replace(/\s+/g, ' ').slice(0, 200) }) },
      )
    }
    if (there.editable) {
      if (items.length) items.push({ kind: 'sep' })
      items.push(
        { label: 'Paste', hint: 'Ctrl+V', lead: <Icon icon={ClipboardPaste} size="sm" />, onSelect: () => void pasteIn() },
        { label: 'Select all', hint: 'Ctrl+A', lead: <Icon icon={TextSelect} size="sm" />, onSelect: () => keyCombo('a', 'KeyA', 65) },
      )
    }
    if (items.length) items.push({ kind: 'sep' })
    items.push(
      { label: 'Back', lead: <Icon icon={ArrowLeft} size="sm" />, onSelect: () => send({ type: 'back' }) },
      { label: 'Forward', lead: <Icon icon={ArrowRight} size="sm" />, onSelect: () => send({ type: 'forward' }) },
      { label: 'Reload', lead: <Icon icon={RotateCw} size="sm" />, onSelect: () => send({ type: 'reload' }) },
      { label: 'Find in the page', hint: 'Ctrl+F', lead: <Icon icon={Search} size="sm" />, onSelect: () => setFinding((f) => f ?? { text: '', count: 0, at: 0 }) },
    )
    setMenu({ ...lastRight.current, items })
  }
  /** The tab's history, as a menu by the button it was asked from: the page it is on is ticked. */
  const historyMenu = (entries: { id: number; title: string; address: string }[], at: number) => {
    // The empty page a tab starts on is not a page of its history.
    const items: MenuEntry[] = entries
      .map((h, i) => ({ h, i }))
      .filter(({ h }) => !blank(h.address))
      .map(({ h, i }) => ({ label: shortened(h.title || host(h.address), 48), hint: host(h.address), checked: i === at, lead: <Icon icon={i === at ? Check : Globe} size="sm" />, onSelect: () => send({ type: 'goTo', id: h.id }) }))
      .reverse()
    setMenu({ ...historyAt.current, items })
  }
  const askHistory = (e: React.MouseEvent) => { e.preventDefault(); historyAt.current = { x: e.clientX, y: e.clientY }; send({ type: 'history' }) }
  const closeFind = () => { send({ type: 'find', text: '' }); setFinding(null); keys.current?.focus({ preventScroll: true }) }
  heard.current = (said) => {
    if (said.type === 'turn') setTurn(said.turn as Turn)
    else if (said.type === 'files') setAsksFiles(String(said.mode ?? 'selectSingle'))
    else if (said.type === 'wants') setWants(said.hosts as string[])
    else if (said.type === 'copied') { if (said.text) void copyText(String(said.text)) }
    else if (said.type === 'zoomed') setZoom(Number(said.zoom) || 1)
    else if (said.type === 'found') setFinding((f) => (f ? { ...f, count: Number(said.count), at: Number(said.at) } : f))
    else if (said.type === 'history') historyMenu(said.entries as { id: number; title: string; address: string }[], Number(said.at))
    else if (said.type === 'menu') pageMenu(said.there as There)
  }
  /** A finger on the page: its touches, as a phone's (Z23). Mouse pointers go as the mouse. */
  const touch = (e: React.PointerEvent) => {
    if (e.pointerType !== 'touch' || tool !== 'browse') return
    e.preventDefault()
    const point = at(e)
    let event: 'touchStart' | 'touchMove' | 'touchEnd' | 'touchCancel'
    if (e.type === 'pointerdown') {
      touches.current.set(e.pointerId, point)
      event = 'touchStart'
    } else if (e.type === 'pointermove') {
      if (!touches.current.has(e.pointerId)) return
      touches.current.set(e.pointerId, point)
      event = 'touchMove'
    } else {
      touches.current.delete(e.pointerId)
      // A finger lifted while others stay is a move of those that stay.
      event = touches.current.size ? 'touchMove' : e.type === 'pointercancel' ? 'touchCancel' : 'touchEnd'
    }
    const points = [...touches.current].map(([id, [x, y]]) => ({ id, x, y }))
    send({ type: 'touch', event, points: event === 'touchEnd' || event === 'touchCancel' ? [] : points })
  }

  // What the place's pages download, as it comes.
  useEffect(() => {
    void readDownloads(session).then(setDownloads, () => {})
    return onCoreEvent('browser.page_download', (e) => {
      if (e.subject !== session) return
      const d = (e.data as { download: Downloaded }).download
      setDownloads((all) => [d, ...all.filter((x) => x.id !== d.id)])
    })
  }, [session])
  // Ctrl with the wheel zooms the page, not Demido's window: the window would otherwise take it.
  useEffect(() => {
    const el = view.current
    if (!el) return
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return
      e.preventDefault()
      send({ type: 'zoom', by: e.deltaY < 0 ? 1 : -1 })
    }
    el.addEventListener('wheel', wheel, { passive: false })
    return () => el.removeEventListener('wheel', wheel)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const go = (to: string) => { if (to.trim()) { send({ type: 'go', address: to.trim() }); setEditing(false); view.current?.focus() } }
  const shown = (b: [number, number, number, number]) => [b[0] - scroll[0], b[1] - scroll[1], b[2], b[3]] as const
  const vw = meta.current?.deviceWidth ?? 1280, vh = meta.current?.deviceHeight ?? 800
  const download = async () => {
    try { await coreSend('POST', '/browser'); toast("Demido's browser is downloaded.", undefined, 'task-done'); setRound((r) => r + 1) } catch (e) { toast(`Not downloaded. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const [offered, setOffered] = useState(true)
  useEffect(() => { if (state === 'none') coreGet<{ offered: boolean }>('/browser').then((s) => setOffered(s.offered), () => {}) }, [state])

  return (
    <aside className="panel lb" aria-label="Browser" data-leaving={leaving ? '' : undefined} data-bare={bare ? '' : undefined} data-own={own ? '' : undefined}>
      {!bare && <header className="lb__tabs">
        <div className="lb__tablist" role="tablist" aria-label="Tabs">
          {tabs.map((t) => (
            <ContextMenu key={t.id} items={[
              { label: 'New tab', lead: <Icon icon={Plus} size="sm" />, onSelect: () => { send({ type: 'newTab' }); setAddress(''); addressBox.current?.focus() } },
              { label: 'Reload', lead: <Icon icon={RotateCw} size="sm" />, onSelect: () => { if (t.id !== front) send({ type: 'activate', id: t.id }); send({ type: 'reload' }) } },
              { kind: 'sep' },
              ...(!blank(t.address) ? [
                { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(t.address) },
                { label: 'In your own browser', lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => openOutside(t.address) },
                { kind: 'sep' as const },
              ] : []),
              { label: 'Close the others', disabled: tabs.length < 2, onSelect: () => tabs.filter((o) => o.id !== t.id).forEach((o) => send({ type: 'closeTab', id: o.id })) },
              { label: 'Close', lead: <Icon icon={X} size="sm" />, onSelect: () => send({ type: 'closeTab', id: t.id }) },
            ]}>
            <span className="lb__tab" role="tab" aria-selected={t.id === front} onAuxClick={(e) => { if (e.button === 1) send({ type: 'closeTab', id: t.id }) }}>
              <button type="button" className="lb__tab-name" onClick={() => send({ type: 'activate', id: t.id })} title={t.address}>
                <Icon icon={Globe} size="sm" /><span>{blank(t.address) ? 'New tab' : t.title || host(t.address)}</span>
              </button>
              <button type="button" className="lb__tab-close" aria-label={`Close ${t.title || 'the tab'}`} onClick={() => send({ type: 'closeTab', id: t.id })}><Icon icon={X} size="sm" /></button>
            </span>
            </ContextMenu>
          ))}
          <Tip label="New tab"><button type="button" className="lb__tab-new" aria-label="New tab" onClick={() => { send({ type: 'newTab' }); setAddress(''); addressBox.current?.focus() }}><Icon icon={Plus} size="sm" /></button></Tip>
        </div>
        <Tip label={wide ? 'Beside the conversation' : 'Whole view'}><Button size="sm" variant="ghost" iconOnly aria-label={wide ? 'Beside the conversation' : 'Whole view'} onClick={onWide}><Icon icon={wide ? Minimize2 : Maximize2} size="sm" /></Button></Tip>
        <Tip label="Close"><Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} size="sm" /></Button></Tip>
      </header>}
      <div className="lb__bar">
        <Tip label="Back (right-click: the tab's history)"><Button size="sm" variant="ghost" iconOnly aria-label="Back" onClick={() => send({ type: 'back' })} onContextMenu={askHistory}><Icon icon={ArrowLeft} size="sm" /></Button></Tip>
        <Tip label="Forward (right-click: the tab's history)"><Button size="sm" variant="ghost" iconOnly aria-label="Forward" onClick={() => send({ type: 'forward' })} onContextMenu={askHistory}><Icon icon={ArrowRight} size="sm" /></Button></Tip>
        <Tip label="Reload"><Button size="sm" variant="ghost" iconOnly aria-label="Reload" onClick={() => send({ type: 'reload' })}><Icon icon={RotateCw} size="sm" /></Button></Tip>
        <form className="lb__address" onSubmit={(e) => { e.preventDefault(); go(address) }}>
          <input ref={addressBox} className="d-input" aria-label="Address" placeholder="Search or type an address" value={address} spellCheck={false}
            onFocus={(e) => { setEditing(true); e.currentTarget.select() }} onBlur={() => setEditing(false)} onChange={(e) => setAddress(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Escape') { setEditing(false); e.currentTarget.blur() } }} />
        </form>
        {zoom !== 1 && <Tip label="As the site made it (Ctrl+0)"><button type="button" className="lb__zoom" onClick={() => send({ type: 'zoom', by: 0 })}>{Math.round(zoom * 100)}%</button></Tip>}
        <Tip label="Find in the page (Ctrl+F)"><Button size="sm" variant="ghost" iconOnly aria-label="Find in the page" pressed={Boolean(finding)} onClick={() => (finding ? closeFind() : setFinding({ text: '', count: 0, at: 0 }))}><Icon icon={Search} size="sm" /></Button></Tip>
        {onAsk && tab && !blank(tab.address) && <Tip label="Ask about this page, beside it"><Button size="sm" variant="ghost" iconOnly aria-label="Ask about this page" pressed={asking} onClick={onAsk}><Icon icon={MessagesSquare} size="sm" /></Button></Tip>}
        {!own && <Tip label={turn.held ? 'Give the browser back to Demido' : 'Keep the browser to yourself: Demido waits until you give it back'}><Button size="sm" variant="ghost" iconOnly aria-label={turn.held ? 'Give the browser back to Demido' : 'Keep the browser to yourself'} pressed={turn.held} onClick={() => send({ type: 'hold', on: !turn.held })}><Icon icon={Hand} size="sm" /></Button></Tip>}
        {tab && !blank(tab.address) && <Tip label="In your own browser"><a className="d-button d-button--ghost d-button--sm d-button--icon" aria-label="In your own browser" href={tab.address} target="_blank" rel="noopener noreferrer"><Icon icon={ExternalLink} size="sm" /></a></Tip>}
        {/* Which set of sign-ins it is in (DECISIONS Z20): a session's is chosen here. */}
        {profile && (own
          ? <span className="lb__profile" title="Your own tabs, in this set of sign-ins">{nameOf(profiles, profile)}</span>
          : <Tip label="The sign-ins this session's browser uses"><select className="lb__profile lb__profile--choose" aria-label="Sign-ins this session's browser uses" value={profile} onChange={(e) => void changeProfile(e.target.value)}>
              {(profiles ?? [{ id: profile, name: nameOf(profiles, profile), private: profile === 'private', size: 0, created_at: 0 }]).map((p) => <option key={p.id} value={p.id}>{p.private ? 'Private: nothing of yours' : `Signed in as in ${p.name}`}</option>)}
            </select></Tip>)}
      </div>
      {password && <p className="lb__note">{profile === 'private'
        ? 'What you sign in to here, the model can use in this session; nothing is kept once its browser closes.'
        : `What you sign in to here is kept in ${nameOf(profiles, profile ?? 'mine')}, and every session that uses it can act as you there.`}</p>}
      <div className="lb__view" ref={view} tabIndex={0} data-tool={tool} style={tool === 'browse' && state === 'open' ? { cursor: pageCursor } : undefined}
        onMouseDown={down} onMouseMove={move} onMouseUp={(e) => void up(e)} onMouseLeave={() => setHover(null)}
        onWheel={(e) => { if (tool === 'browse' && !e.ctrlKey && !e.metaKey) mouse('mouseWheel', e, { deltaX: e.deltaX, deltaY: e.deltaY, button: 'none' }) }}
        onPointerDown={touch} onPointerMove={touch} onPointerUp={touch} onPointerCancel={touch}
        onDragOver={(e) => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy' } }}
        onDrop={(e) => { if (e.dataTransfer.files.length) { e.preventDefault(); void giveFiles([...e.dataTransfer.files], at(e)) } }}
        onContextMenu={(e) => e.preventDefault()} onKeyDown={(e) => key(e, 'down')} onKeyUp={(e) => key(e, 'up')}
        onPaste={(e) => { const text = e.clipboardData.getData('text'); if (text) { e.preventDefault(); send({ type: 'text', text }) } }}>
        {/* Where the keys go, so that an input method (IME) can put words together in it before they are written. */}
        <textarea ref={keys} className="lb__keys" aria-label="Type into the page" tabIndex={-1} autoComplete="off" spellCheck={false}
          onCompositionUpdate={(e) => send({ type: 'ime', text: e.data, start: e.data.length, end: e.data.length })}
          onCompositionEnd={(e) => { send({ type: 'text', text: e.data }); e.currentTarget.value = '' }}
          onInput={(e) => { if (!(e.nativeEvent as InputEvent).isComposing) e.currentTarget.value = '' }} />
        <canvas ref={canvas} className="lb__page" aria-label={tab?.title || 'The page'} />
        <svg className="lb__marks" viewBox={`0 0 ${vw} ${vh}`} preserveAspectRatio="none" aria-hidden="true">
          {hover && tool !== 'browse' && <rect className="lb__hover" x={hover[0]} y={hover[1]} width={hover[2]} height={hover[3]} />}
          {marks.map((m) => {
            const [x, y, w, h] = shown(m.box)
            return (
              <g key={m.n} className="lb__mark" data-kind={m.kind}>
                {m.kind === 'pen' && m.path ? <polyline points={m.path.map(([px, py]) => `${px - scroll[0]},${py - scroll[1]}`).join(' ')} />
                  : m.kind === 'note' ? <circle cx={x} cy={y} r={6} />
                  : <rect x={x} y={y} width={w} height={h} rx={m.kind === 'pick' ? 3 : 2} />}
                <circle className="lb__badge" cx={m.kind === 'note' ? x + 12 : x} cy={m.kind === 'note' ? y - 12 : y} r={10} />
                <text x={m.kind === 'note' ? x + 12 : x} y={(m.kind === 'note' ? y - 12 : y) + 4}>{m.n}</text>
              </g>
            )
          })}
          {drawing && (tool === 'pen'
            ? <polyline className="lb__drawing" points={drawing.path.map(([px, py]) => `${px},${py}`).join(' ')} />
            : <rect className="lb__drawing" x={Math.min(drawing.from[0], drawing.to[0])} y={Math.min(drawing.from[1], drawing.to[1])} width={Math.abs(drawing.to[0] - drawing.from[0])} height={Math.abs(drawing.to[1] - drawing.from[1])} />)}
        </svg>
        {noting && (
          <form className="lb__noting" style={{ left: `${((noting.at[0] - scroll[0]) / vw) * 100}%`, top: `${((noting.at[1] - scroll[1]) / vh) * 100}%` }}
            onSubmit={(e) => { e.preventDefault(); const text = (new FormData(e.currentTarget).get('note') as string).trim(); if (text) add({ kind: 'note', box: [noting.at[0], noting.at[1], 0, 0], note: text, element: noting.element }); setNoting(null) }}>
            <input name="note" className="d-input" autoFocus placeholder="A note" aria-label="A note" onKeyDown={(e) => { e.stopPropagation(); if (e.key === 'Escape') setNoting(null) }} onKeyUp={(e) => e.stopPropagation()} />
          </form>
        )}
        {state !== 'open' && (
          <div className="panel__empty lb__cover">
            <span className="panel__empty-art"><Icon icon={Globe} size="xl" /></span>
            {state === 'connecting' ? <p><Glyph name="task-running" busy /></p>
              : state === 'none' ? (offered ? <><p>No browser yet.</p><Button size="sm" onClick={() => void download()}><Icon icon={Download} size="sm" />Download (about 130 MB)</Button></> : <p>Not on this system yet.</p>)
              : <><p>{problem ?? 'The browser stopped.'}</p><Button size="sm" onClick={() => setRound((r) => r + 1)}>Open again</Button></>}
          </div>
        )}
        {state === 'open' && tab && blank(tab.address) && !editing && <div className="lb__blank"><Icon icon={Globe} size="xl" /><p>Type an address above.</p></div>}
        {/* Turns (Z23): what the model is doing on the page, and the person's hold on it. */}
        {!own && state === 'open' && (turn.acting || turn.held) && (
          <div className="lb__turn" role="status" onMouseDown={(e) => e.stopPropagation()}>
            {turn.held ? (
              <><Icon icon={Hand} size="sm" /><span>{turn.waiting ? 'You have the browser. Demido is waiting for it.' : 'You have the browser: Demido waits until you give it back.'}</span>
                <Button size="sm" onClick={() => send({ type: 'hold', on: false })}>Give it back</Button></>
            ) : (
              <><Glyph name="task-running" busy /><span>Demido is {ACTS[turn.acting ?? ''] ?? 'using the page'}.</span>
                <Button size="sm" onClick={() => send({ type: 'hold', on: true })}>Take over</Button></>
            )}
          </div>
        )}
        {asksFiles && state === 'open' && (
          <div className="lb__turn" role="status" onMouseDown={(e) => e.stopPropagation()}>
            <Icon icon={FileUp} size="sm" /><span>The page asks for {asksFiles === 'selectMultiple' ? 'files' : 'a file'}. Only you choose {asksFiles === 'selectMultiple' ? 'them' : 'it'}.</span>
            <Button size="sm" variant="primary" onClick={() => filePick.current?.click()}>Choose…</Button>
            <Button size="sm" variant="ghost" onClick={noFiles}>Not now</Button>
          </div>
        )}
        {wants.length > 0 && state === 'open' && !asksFiles && (
          <div className="lb__turn lb__turn--asks" role="status" onMouseDown={(e) => e.stopPropagation()}>
            <Icon icon={ShieldQuestion} size="sm" />
            <span>This server’s page wants to load from {wants.join(', ')}. What is in the session’s folder could be sent there.</span>
            <Button size="sm" onClick={() => mayLoad(true)}>Let it</Button>
            <Button size="sm" variant="primary" onClick={() => mayLoad(false)}>Do not</Button>
          </div>
        )}
        {finding && (
          <form className="lb__find" role="search" onMouseDown={(e) => e.stopPropagation()} onKeyDown={(e) => e.stopPropagation()} onKeyUp={(e) => e.stopPropagation()}
            onSubmit={(e) => { e.preventDefault(); send({ type: 'find', text: finding.text, back: false }) }}>
            <input className="d-input" autoFocus aria-label="Find in the page" placeholder="Find in the page" value={finding.text}
              onChange={(e) => { const text = e.target.value; setFinding({ text, count: 0, at: 0 }); send({ type: 'find', text, back: false }) }}
              onKeyDown={(e) => { if (e.key === 'Escape') closeFind(); else if (e.key === 'Enter' && e.shiftKey) { e.preventDefault(); send({ type: 'find', text: finding.text, back: true }) } }} />
            <span className="lb__find-count" aria-live="polite">{finding.text ? (finding.count ? `${finding.at} of ${finding.count}` : 'None') : ''}</span>
            <Button size="sm" variant="ghost" iconOnly aria-label="The one before" disabled={!finding.count} onClick={() => send({ type: 'find', text: finding.text, back: true })}><Icon icon={ChevronUp} size="sm" /></Button>
            <Button size="sm" variant="ghost" iconOnly aria-label="The next" disabled={!finding.count} onClick={() => send({ type: 'find', text: finding.text, back: false })}><Icon icon={ChevronDown} size="sm" /></Button>
            <Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={closeFind}><Icon icon={X} size="sm" /></Button>
          </form>
        )}
        {downloads.length > 0 && (
          <ul className="lb__downloads" aria-label="Downloads" onMouseDown={(e) => e.stopPropagation()}>
            {downloads.slice(0, 4).map((d) => (
              <li key={d.id} className="lb__download">
                <Icon icon={Download} size="sm" />
                <span className="lb__download-name" title={d.address}>{d.name}</span>
                <span className="lb__download-state">{d.state === 'done' ? sizeOf(d.received) : d.state === 'stopped' ? (d.why ?? 'Stopped') : d.total ? `${Math.floor((d.received / d.total) * 100)}%` : sizeOf(d.received)}</span>
                {d.state === 'done' && <a className="d-button d-button--sm d-button--ghost" href={downloadUrl(d.id)} download={d.name}>Save</a>}
                <Tip label={d.state === 'downloading' ? 'Stop it' : 'Forget it'}><button type="button" className="lb__tab-close" aria-label={d.state === 'downloading' ? `Stop ${d.name}` : `Forget ${d.name}`}
                  onClick={() => void forgetDownload(d.id).then(() => setDownloads((all) => all.filter((x) => x.id !== d.id)))}><Icon icon={X} size="sm" /></button></Tip>
              </li>
            ))}
          </ul>
        )}
      </div>
      <input ref={filePick} type="file" hidden multiple={asksFiles === 'selectMultiple'} onChange={(e) => { const files = [...(e.target.files ?? [])]; e.target.value = ''; void giveFiles(files) }} />
      <MenuAt at={menu} items={menu?.items ?? []} onClose={() => { setMenu(null); keys.current?.focus({ preventScroll: true }) }} />
      {state === 'open' && !own && (
        <div className="lb__tools" role="toolbar" aria-label="Marks">
          {TOOLS.map((t) => (
            <Tip key={t.tool} label={t.label}><button type="button" className={cx('lb__tool', tool === t.tool && 'is-on')} aria-pressed={tool === t.tool} aria-label={t.label} onClick={() => { setTool(t.tool); setHover(null); setNoting(null) }}><Icon icon={t.icon} size="sm" /></button></Tip>
          ))}
          <span className="lb__tools-sep" />
          <Tip label="Into the message box, as words"><button type="button" className="lb__tool lb__tool--send" disabled={marks.length === 0} aria-label="Put the marks into the message box" onClick={() => { insert(session, asText(marks, tab)); toast(`${marks.length} ${marks.length === 1 ? 'mark' : 'marks'} in the message box.`) }}><Icon icon={MessageSquarePlus} size="sm" /><span>{marks.length}</span></button></Tip>
          <Tip label="Clear the marks"><button type="button" className="lb__tool" disabled={marks.length === 0} aria-label="Clear the marks" onClick={() => setMarks([])}><Icon icon={Trash2} size="sm" /></button></Tip>
        </div>
      )}
      {problem && state === 'open' && <p className="lb__problem" role="status" onAnimationEnd={() => setProblem(null)}>{problem}</p>}
    </aside>
  )
}
