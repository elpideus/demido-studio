/* A place of Demido's browser, live (DECISIONS Z12 to Z16, Z23, Z28): the socket its pages are drawn and used over. What the
   browser says is kept here, and what it can be told is done from here; how both look is stage.tsx and toolbar.tsx. Whether a
   page loads, where it goes and why it did not come is the core's word, never this window's guess. */
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { onCoreEvent } from '@/data/core'
import { isPerson, keepUpload, liveOf, nameOf, onDownloads, readDownloads, readProfiles, sessionProfile, useBrowser, useProfileIn, type Download, type TabFacts } from '@/data/browser'
import { toast } from '@/data/toasts'
import { useOwnDocument } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { isPrivate, mayBeLeft } from './downloads'
import { lastClosed, wasClosed, watchKept } from './kept'
import type { SoundHere } from './sound'
import { blank, broken, whyNot } from './words'

interface Meta { deviceWidth: number; deviceHeight: number; scrollOffsetX?: number; scrollOffsetY?: number }
export type Point = [number, number]
export type Box = [number, number, number, number]
/** What the page says is at a point. */
export interface Described { tag: string; role: string | null; label: string | null; text: string; href: string | null; selector: string; box: Box }
export interface Turn { held: boolean; acting: string | null; waiting: boolean }
/** What a right-click lands on, as the page says (Z23). */
export interface There { link: string | null; linkWords: string | null; picture: string | null; chosen: string; editable: boolean }
export interface Step { id: number; title: string; address: string }
/** `asked`: how often it was asked for, so that asking again comes back to its box. */
export interface Finding { text: string; count: number; at: number; asked: number }
/** A box a page put up and waits at (Z31). `inside`: another site's, shown in the page. `again`: it is not its first. */
export interface PageBox { id: number; kind: 'alert' | 'confirm' | 'prompt' | 'beforeunload'; site: string; inside: boolean; said: string; written: string; again: boolean }

export type Live = ReturnType<typeof useLive>

/** `resume`: where the model last was, to go back to when the place comes up empty (it closes when nobody uses it). */
export function useLive(owner: string, resume?: string) {
  const own = isPerson(owner)
  const socket = useRef<WebSocket | null>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  /** What the page is laid out in, and where the keys go. */
  const view = useRef<HTMLDivElement>(null)
  const keys = useRef<HTMLTextAreaElement>(null)
  const meta = useRef<Meta | null>(null)
  /** The pictures of the page that came, and the last of them that was drawn. */
  const came = useRef(0), drawn = useRef(0)
  const [scroll, setScroll] = useState<Point>([0, 0])
  const [state, setState] = useState<'connecting' | 'open' | 'closed' | 'none'>('connecting')
  const [problem, setProblem] = useState<string | null>(null)
  const [round, setRound] = useState(0)
  const [said, setSaid] = useState<{ tabs: TabFacts[]; front: string | null } | null>(null)
  // Until the browser answers, the tabs are those the window knows of already.
  const known = useBrowser((s) => s.groups?.find((g) => g.owner === owner))
  const tabs = said?.tabs ?? known?.tabs ?? NONE
  const front = said ? said.front : known?.front ?? null
  const tab = tabs.find((t) => t.id === front)
  const [steps, setSteps] = useState<{ entries: Step[]; at: number }>({ entries: [], at: -1 })
  const [password, setPassword] = useState(false)
  const [cursor, setCursor] = useState('default')
  const [turn, setTurn] = useState<Turn>({ held: false, acting: null, waiting: false })
  const [asksFiles, setAsksFiles] = useState<'one' | 'several' | null>(null)
  const [box, setBox] = useState<PageBox | null>(null)
  /** Where the page wanted to open a window by itself. */
  const [notOpened, setNotOpened] = useState<string | null>(null)
  const [wants, setWants] = useState<string[]>([])
  /** Whether its tabs are heard here, or why not. */
  const [sound, setSound] = useState<SoundHere>('none')
  const [zoom, setZoom] = useState(1)
  const [finding, setFinding] = useState<Finding | null>(null)
  const [there, setThere] = useState<There | null>(null)
  const [downloads, setDownloads] = useState<Download[]>([])
  const asks = useRef(new Map<number, (d: Described | null) => void>())
  const nextAsk = useRef(1)
  const resumeAt = useRef(resume)
  useEffect(() => { resumeAt.current = resume }, [resume])
  /** The tabs the person closes: a page may ask first whether it may be left, and then it stays. */
  const closing = useRef(new Map<string, TabFacts>())
  /** A tab to load again once it is in front: the browser reloads the one that is. */
  const reloads = useRef<string | null>(null)
  /** The page in front, by its tab and address: what is asked for on one is not asked for on the next. */
  const on = useRef('')

  const send = useCallback((message: object) => { if (socket.current?.readyState === WebSocket.OPEN) socket.current.send(JSON.stringify(message)) }, [])
  const sizeNow = useCallback(() => {
    const r = view.current?.getBoundingClientRect()
    if (r) send({ type: 'size', width: Math.round(r.width), height: Math.round(r.height), scale: Math.min(window.devicePixelRatio || 1, 2) })
  }, [send])

  const heard = useRef<(said: Said) => void>(() => {})
  heard.current = (said) => {
    switch (said.type) {
      case 'tabs': {
        setSaid({ tabs: said.tabs, front: said.front })
        const now = said.tabs.find((t) => t.id === said.front)
        const here = now ? `${now.id} ${now.address.replace(/#.*$/, '')}` : ''
        if (on.current && on.current !== here) { setPassword(false); setThere(null); setFinding(null) }
        // A tab whose page is not there yet does not show the page of the one before it.
        if (now && (!now.title || now.loading || now.waiting) && !on.current.startsWith(`${now.id} `)) { const c = canvas.current; c?.getContext('2d')?.clearRect(0, 0, c.width, c.height) }
        on.current = here
        // How far back and forward go from here.
        if (now) send({ type: 'history' })
        for (const [id, was] of closing.current) if (!said.tabs.some((t) => t.id === id)) { closing.current.delete(id); wasClosed(owner, was) }
        if (reloads.current && reloads.current === said.front) { reloads.current = null; send({ type: 'reload' }) }
        // The place came up empty: back to where the model was.
        if (resumeAt.current && now && said.tabs.length === 1 && blank(now.address)) {
          send({ type: 'go', address: resumeAt.current })
        }
        resumeAt.current = undefined
        return
      }
      case 'problem': {
        if (/not downloaded/i.test(said.message)) setState('none')
        // An address that is not gone to: the page that is there stays.
        else if (said.address) { const why = whyNot(said.message, said.address); toast(`${why.title}. ${why.text}`, undefined, 'task-failed') }
        else if (on.current) toast(sentence(said.message), undefined, 'task-failed')
        setProblem(said.message)
        return
      }
      case 'turn': return setTurn(said.turn)
      case 'cursor': return setCursor(String(said.cursor))
      case 'focus': return setPassword(said.password)
      case 'files': return setAsksFiles(said.mode === null ? null : said.mode === 'selectMultiple' ? 'several' : 'one')
      case 'box': return setBox(said.box)
      case 'notOpened': return setNotOpened(said.address)
      case 'wants': return setWants(said.hosts)
      case 'sound': return setSound(said.sound)
      case 'zoomed': return setZoom(Number(said.zoom) || 1)
      case 'found': return setFinding((f) => f && { ...f, count: said.count, at: said.at })
      case 'history': return setSteps({ entries: said.entries, at: said.at })
      case 'menu': return setThere(said.there)
      case 'copied': if (said.text) void copyText(said.text); return
      case 'described': {
        const done = asks.current.get(said.ask)
        asks.current.delete(said.ask)
        done?.(said.element)
      }
    }
  }

  useEffect(() => {
    setState('connecting')
    setProblem(null)
    setBox(null)
    setNotOpened(null)
    setSound('none')
    on.current = ''
    closing.current.clear()
    const ws = new WebSocket(liveOf(owner))
    socket.current = ws
    ws.onopen = () => { setState('open'); sizeNow() }
    ws.onclose = () => { if (socket.current === ws) { setBox(null); setState((s) => (s === 'none' ? s : 'closed')) } }
    ws.onmessage = async (event) => {
      const said = JSON.parse(event.data as string) as Said | { type: 'frame'; data: string; meta: Meta }
      if (said.type !== 'frame') return heard.current(said)
      meta.current = said.meta
      const [x, y] = [said.meta.scrollOffsetX ?? 0, said.meta.scrollOffsetY ?? 0]
      setScroll((s) => (s[0] === x && s[1] === y ? s : [x, y]))
      const mine = ++came.current
      const picture = await createImageBitmap(new Blob([Uint8Array.from(atob(said.data), (c) => c.charCodeAt(0))], { type: 'image/jpeg' }))
      const c = canvas.current
      // One that came later may have been ready first.
      if (c && mine > drawn.current) {
        drawn.current = mine
        if (c.width !== picture.width || c.height !== picture.height) { c.width = picture.width; c.height = picture.height }
        c.getContext('2d')?.drawImage(picture, 0, 0)
      }
      picture.close()
    }
    return () => { socket.current = null; ws.close() }
  }, [owner, round, sizeNow])

  // Watching is a word too: the core lets a quiet view go after two minutes, and a view shown again comes back.
  const page = useOwnDocument()
  useEffect(() => {
    const here = setInterval(() => { if (page.visibilityState === 'visible') send({ type: 'here' }) }, 30_000)
    const back = () => { if (page.visibilityState === 'visible' && socket.current && socket.current.readyState > WebSocket.OPEN) setRound((r) => r + 1) }
    page.addEventListener('visibilitychange', back)
    return () => { clearInterval(here); page.removeEventListener('visibilitychange', back) }
  }, [page, send])

  // The page is laid out at the size it is shown at; and Ctrl with the wheel makes it larger, not Demido's window.
  useLayoutEffect(() => {
    const el = view.current
    if (!el) return
    let wait: ReturnType<typeof setTimeout> | undefined
    const seen = new ResizeObserver(() => { clearTimeout(wait); wait = setTimeout(sizeNow, 150) })
    const wheel = (e: WheelEvent) => { if (e.ctrlKey || e.metaKey) { e.preventDefault(); send({ type: 'zoom', by: e.deltaY < 0 ? 1 : -1 }) } }
    seen.observe(el)
    el.addEventListener('wheel', wheel, { passive: false })
    return () => { seen.disconnect(); clearTimeout(wait); el.removeEventListener('wheel', wheel) }
  }, [send, sizeNow])

  useEffect(watchKept, [])

  useEffect(() => {
    void readDownloads(owner).then(setDownloads, () => {})
    return onDownloads((how, subject) => { if (subject === owner) setDownloads(how) })
  }, [owner])

  // ───────── what it is told ─────────

  const toPage = () => keys.current?.focus({ preventScroll: true })
  const go = (typed: string) => {
    const address = typed.trim()
    if (!address) return
    send({ type: 'go', address })
    toPage()
  }
  const newTab = (address?: string) => send(address ? { type: 'newTab', address } : { type: 'newTab' })
  // The empty page a tab starts on is no step of its history.
  const near = (by: 1 | -1) => { const s: Step | undefined = steps.entries[steps.at + by]; return s && !blank(s.address) ? s : null }
  const reload = (fresh = false) => {
    // One that never opened is sent where it was going: there is nothing of it to load again.
    if (tab?.failed?.address) return go(tab.failed.address)
    if (tab && !blank(tab.address)) send(fresh ? { type: 'reload', fresh } : { type: 'reload' })
  }
  const activate = (id: string) => { setSaid({ tabs, front: id }); send({ type: 'activate', id }) }
  const closeTab = (id: string) => {
    const close = () => {
      const t = tabs.find((x) => x.id === id)
      if (t) closing.current.set(id, t)
      send({ type: 'closeTab', id })
    }
    if (tabs.length === 1 && isPrivate(owner)) void mayBeLeft(owner).then((yes) => { if (yes) close() })
    else close()
  }

  return {
    owner, own, canvas, view, keys, meta, scroll, state, problem, tabs, front, tab, loading: state === 'open' && Boolean(tab?.loading), password, cursor, turn, asksFiles, box, notOpened, wants, sound, zoom, finding, there, downloads, steps, canBack: Boolean(near(-1)), canForward: Boolean(near(1)),
    /** Why the page in front did not open. */
    failed: tab?.failed ?? (tab && broken(tab.address) && !tab.loading ? { address: '', said: '' } : null),
    send, toPage, go, newTab, closeTab, reload,
    again: () => setRound((r) => r + 1),
    back: () => { if (near(-1)) send({ type: 'back' }) },
    forward: () => { if (near(1)) send({ type: 'forward' }) },
    goTo: (to: Step) => send({ type: 'goTo', id: to.id }),
    stop: () => send({ type: 'stop' }),
    activate,
    pin: (id: string, on: boolean) => send({ type: 'pin', id, on }),
    mute: (id: string, on: boolean) => send({ type: 'mute', id, on }),
    /** Opens the tabs here anew, to be heard: they were opened from another computer. */
    withSound: () => send({ type: 'withSound' }),
    /** Puts a tab in front of another one, or last. */
    move: (id: string, before: string | null) => { if (id !== before) send({ type: 'move', id, before }) },
    /** Says to the page what the person said to its box. `text`: what they wrote in it. `noMore`: it may put up no more. */
    answer: (yes: boolean, text = '', noMore = false) => { if (box) { send({ type: 'answer', id: box.id, yes, text, noMore }); setBox(null); toPage() } },
    openOther: (yes: boolean) => { send({ type: 'openOther', yes }); setNotOpened(null) },
    reloadOther: (id: string) => { reloads.current = id; activate(id) },
    reopen: () => { const address = lastClosed(owner); if (address) newTab(address) },
    hold: (on: boolean) => { setTurn((t) => ({ ...t, held: on })); send({ type: 'hold', on }) },
    zoomBy: (by: 1 | -1 | 0) => send({ type: 'zoom', by }),
    find: (text: string, back = false) => { setFinding((f) => (f?.text === text ? f : { text, count: 0, at: 0, asked: f?.asked ?? 0 })); send({ type: 'find', text, back }) },
    openFind: () => setFinding((f) => ({ text: '', count: 0, at: 0, ...f, asked: (f?.asked ?? 0) + 1 })),
    closeFind: () => { send({ type: 'find', text: '' }); setFinding(null); toPage() },
    closeMenu: () => setThere(null),
    mayLoad: (yes: boolean) => { send({ type: 'mayLoad', hosts: wants, yes }); setWants([]) },
    noFiles: () => { send({ type: 'noFiles' }); setAsksFiles(null) },
    forgot: (id: string) => setDownloads((all) => all.filter((d) => d.id !== id)),
    /** Files for the page: for what it asked (no point), or dropped on it at a point. */
    giveFiles: async (files: File[], at?: Point) => {
      if (!files.length) return
      try {
        toast(files.length === 1 ? `Giving the page ${files[0].name}…` : `Giving the page ${files.length} files…`)
        const ids = await Promise.all(files.map((f) => keepUpload(owner, f)))
        send(at ? { type: 'giveFiles', ids, x: at[0], y: at[1] } : { type: 'giveFiles', ids })
        if (!at) setAsksFiles(null)
      } catch (e) { toast(`Not given to the page. ${(e as Error).message}`, undefined, 'task-failed') }
    },
    /** What is at a point of the page, or in a box on it. */
    describe: (x: number, y: number, w = 0, h = 0) => new Promise<Described | null>((done) => {
      const ask = nextAsk.current++
      asks.current.set(ask, done)
      send({ type: 'describe', x, y, w, h, ask })
      setTimeout(() => { if (asks.current.delete(ask)) done(null) }, 4000)
    }),
    /** A point on the view, in the page's own pixels. */
    at: (e: { clientX: number; clientY: number }): Point => {
      const r = canvas.current!.getBoundingClientRect(), m = meta.current
      return [((e.clientX - r.left) / r.width) * (m?.deviceWidth ?? r.width), ((e.clientY - r.top) / r.height) * (m?.deviceHeight ?? r.height)]
    },
  }
}

const NONE: TabFacts[] = []
const sentence = (words: string) => `${words.charAt(0).toUpperCase()}${words.slice(1)}${/[.!?]$/.test(words) ? '' : '.'}`

type Said =
  | { type: 'tabs'; tabs: TabFacts[]; front: string | null }
  | { type: 'problem'; message: string; address?: string | null }
  | { type: 'box'; box: PageBox | null }
  | { type: 'notOpened'; address: string | null }
  | { type: 'turn'; turn: Turn }
  | { type: 'cursor'; cursor: string }
  | { type: 'focus'; password: boolean }
  | { type: 'files'; mode: string | null }
  | { type: 'wants'; hosts: string[] }
  | { type: 'sound'; sound: SoundHere }
  | { type: 'zoomed'; zoom: number }
  | { type: 'found'; count: number; at: number }
  | { type: 'history'; entries: Step[]; at: number }
  | { type: 'menu'; there: There }
  | { type: 'copied'; text: string }
  | { type: 'described'; ask: number; element: Described | null }

/** Which set of sign-ins a place is in. The person's own tabs are in the set they are named by; a session's is chosen. */
export function useSigns(owner: string) {
  const own = isPerson(owner)
  const profiles = useBrowser((s) => s.profiles)
  const [chosen, setChosen] = useState<string | null>(null)
  useEffect(() => { if (!useBrowser.getState().profiles) void readProfiles() }, [])
  useEffect(() => {
    if (own) return
    const read = () => void sessionProfile(owner).then((p) => setChosen(p.profile), () => {})
    read()
    // A model asks for other sign-ins, too; and a set made the person's alone is no session's any more.
    return onCoreEvent('browser.profile', (e) => { if (!e.subject || e.subject === owner) read() })
  }, [owner, own])
  const profile = own ? owner.slice('person:'.length) : chosen
  return {
    profile,
    /** Those it can be in: one that is the person's alone is not for a session. */
    profiles: profiles?.length ? profiles.filter((p) => own || !p.alone) : profile ? [{ id: profile, name: nameOf(profiles, profile), private: profile === 'private', alone: false, size: 0, created_at: 0 }] : [],
    name: profile ? nameOf(profiles, profile) : '',
    /** For a session: from its next page. */
    choose: async (to: string) => {
      try {
        setChosen((await useProfileIn(owner, to)).profile)
        toast(to === 'private' ? 'This session’s browser is Private now: nothing of yours is in it.' : `This session’s browser uses your sign-ins in ${nameOf(profiles, to)} now.`, undefined, 'task-done')
      } catch (e) { toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed') }
    },
  }
}
