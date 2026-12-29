/* A place of Demido's browser, live (DECISIONS Z12 to Z16, Z23): the socket its pages are drawn and used over. What the
   browser says is kept here, and what it can be told is done from here; how both look is stage.tsx and toolbar.tsx. */
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { onCoreEvent } from '@/data/core'
import { isPerson, keepUpload, liveOf, nameOf, readDownloads, readProfiles, sessionProfile, useBrowser, useProfileIn, type Download, type TabFacts } from '@/data/browser'
import { toast } from '@/data/toasts'
import { useOwnDocument } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { lastClosed, wasClosed, wasOn } from './kept'
import { blank, broken, readable, whyNot } from './words'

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
/** A page that did not open, in which tab, and what the core said of it. */
export interface Failed { tab: string; address: string; said: string }

/** The longest a page is said to be loading: the browser gives up on one that answers nothing a little before. */
const LOADS_AT_MOST = 35_000
/** How long the person stays on a page before it counts as one they were on: an address that only sends on is not. */
const STAYED = 1_500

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
  const [loading, setLoading] = useState(false)
  const [failed, setFailed] = useState<Failed | null>(null)
  const [password, setPassword] = useState(false)
  const [cursor, setCursor] = useState('default')
  const [turn, setTurn] = useState<Turn>({ held: false, acting: null, waiting: false })
  const [asksFiles, setAsksFiles] = useState<'one' | 'several' | null>(null)
  const [wants, setWants] = useState<string[]>([])
  const [zoom, setZoom] = useState(1)
  const [finding, setFinding] = useState<Finding | null>(null)
  const [there, setThere] = useState<There | null>(null)
  const [downloads, setDownloads] = useState<Download[]>([])
  const asks = useRef(new Map<number, (d: Described | null) => void>())
  const nextAsk = useRef(1)
  const resumeAt = useRef(resume)
  useEffect(() => { resumeAt.current = resume }, [resume])
  /** A tab sent somewhere, and what it was before: once it is something else, its page is there. A new tab is not made yet:
      it is the one that comes in front instead of `from`. */
  const going = useRef<{ address: string; tab: string | null; from: string | null; was: string; again: boolean } | null>(null)
  /** A tab to load again once it is in front: the browser reloads the one that is. */
  const reloads = useRef<string | null>(null)
  /** The page in front, by its tab and address: what is asked for on one is not asked for on the next. */
  const on = useRef('')

  const send = useCallback((message: object) => { if (socket.current?.readyState === WebSocket.OPEN) socket.current.send(JSON.stringify(message)) }, [])
  const sizeNow = useCallback(() => {
    const r = view.current?.getBoundingClientRect()
    if (r) send({ type: 'size', width: Math.round(r.width), height: Math.round(r.height), scale: Math.min(window.devicePixelRatio || 1, 2) })
  }, [send])
  const arrived = () => { going.current = null; setLoading(false) }

  const heard = useRef<(said: Said) => void>(() => {})
  heard.current = (said) => {
    switch (said.type) {
      case 'tabs': {
        setSaid({ tabs: said.tabs, front: said.front })
        const now = said.tabs.find((t) => t.id === said.front)
        const here = now ? `${now.id} ${now.address.replace(/#.*$/, '')}` : ''
        if (on.current && on.current !== here) { setPassword(false); setAsksFiles(null); setThere(null); setFinding(null) }
        // A tab with no page yet does not show the page of the one before it.
        if (now && !now.title && !on.current.startsWith(`${now.id} `)) { const c = canvas.current; c?.getContext('2d')?.clearRect(0, 0, c.width, c.height) }
        on.current = here
        // How far back and forward go from here.
        if (now) send({ type: 'history' })
        const g = going.current
        if (g && now) {
          // It is known by its address at once, and has a title when its page comes.
          if (now.id !== g.tab && now.id !== g.from) { g.tab = now.id; g.was = now.title ? '' : whatIs(now) }
          if (now.id === g.tab && (g.again || ((now.title || broken(now.address)) && whatIs(now) !== g.was))) arrived()
        }
        setFailed((f) => {
          const at = f && said.tabs.find((t) => t.id === f.tab)
          return f && at && (!at.title || blank(at.address) || broken(at.address) || readable(at.address) === readable(f.address)) ? f : null
        })
        if (reloads.current && reloads.current === said.front) { reloads.current = null; send({ type: 'reload' }) }
        // The place came up empty: back to where the model was.
        if (resumeAt.current && now && said.tabs.length === 1 && blank(now.address)) {
          going.current = { address: resumeAt.current, tab: now.id, from: now.id, was: whatIs(now), again: false }
          setLoading(true)
          send({ type: 'go', address: resumeAt.current })
        }
        resumeAt.current = undefined
        return
      }
      case 'problem': {
        const g = going.current
        const at = g && tabs.find((t) => t.id === g.tab)
        if (/not downloaded/i.test(said.message)) setState('none')
        // It left its page, or had none: what happened stands in its place. Else the page is still there.
        else if (g?.tab && (LEFT.test(said.message) || !at || blank(at.address))) setFailed({ tab: g.tab, address: g.address, said: said.message })
        else if (g) { const why = whyNot(said.message, g.address); toast(`${why.title}. ${why.text}`, undefined, 'task-failed') }
        else if (on.current) toast(sentence(said.message), undefined, 'task-failed')
        setProblem(said.message)
        arrived()
        return
      }
      // A model is opening another page there.
      case 'turn': setTurn(said.turn); if (said.turn.acting) setFailed(null); return
      case 'cursor': return setCursor(String(said.cursor))
      case 'focus': return setPassword(said.password)
      case 'files': return setAsksFiles(said.mode === 'selectMultiple' ? 'several' : 'one')
      case 'wants': return setWants(said.hosts)
      case 'zoomed': return setZoom(Number(said.zoom) || 1)
      case 'found': return setFinding((f) => f && { ...f, count: said.count, at: said.at })
      case 'history': return setSteps({ entries: said.entries, at: said.at })
      case 'menu': return setThere(said.there)
      case 'copied': if (said.text) void copyText(said.text); return
      case 'dialog': toast(`The page said: ${said.message}`); return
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
    setLoading(false)
    going.current = null
    on.current = ''
    const ws = new WebSocket(liveOf(owner))
    socket.current = ws
    ws.onopen = () => { setState('open'); sizeNow() }
    ws.onclose = () => { if (socket.current === ws) { setLoading(false); setState((s) => (s === 'none' ? s : 'closed')) } }
    ws.onmessage = async (event) => {
      const said = JSON.parse(event.data as string) as Said | { type: 'frame'; data: string; meta: Meta }
      if (said.type !== 'frame') return heard.current(said)
      meta.current = said.meta
      const [x, y] = [said.meta.scrollOffsetX ?? 0, said.meta.scrollOffsetY ?? 0]
      setScroll((s) => (s[0] === x && s[1] === y ? s : [x, y]))
      const picture = await createImageBitmap(new Blob([Uint8Array.from(atob(said.data), (c) => c.charCodeAt(0))], { type: 'image/jpeg' }))
      const c = canvas.current
      if (c) {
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

  useEffect(() => {
    if (!loading) return
    const enough = setTimeout(() => setLoading(false), LOADS_AT_MOST)
    return () => clearTimeout(enough)
  }, [loading])

  const keeps = own && owner !== 'person:private' && said !== null && !loading
  useEffect(() => {
    if (!keeps || !tab || blank(tab.address) || broken(tab.address)) return
    const stayed = setTimeout(() => { const here = `${tab.id} ${tab.address}`; wasOn(tab, lastOn.get(owner) === here); lastOn.set(owner, here) }, STAYED)
    return () => clearTimeout(stayed)
  }, [keeps, owner, tab?.id, tab?.address, tab?.title])

  useEffect(() => {
    const seen = new Set<string>()
    void readDownloads(owner).then((all) => { for (const d of all) seen.add(d.id); setDownloads(all) }, () => {})
    return onCoreEvent('browser.page_download', (e) => {
      if (e.subject !== owner) return
      const d = (e.data as unknown as { download: Download }).download
      setDownloads((all) => (all.some((x) => x.id === d.id) ? all.map((x) => (x.id === d.id ? d : x)) : [d, ...all]))
      // An address that is a file: no page comes of it.
      if (!seen.has(d.id)) arrived()
      seen.add(d.id)
    })
  }, [owner])

  // ───────── what it is told ─────────

  const toPage = () => keys.current?.focus({ preventScroll: true })
  const sets = (address: string, { again = false, inNew = false } = {}) => {
    going.current = { address, tab: inNew ? null : front, from: front, was: whatIs(tab), again }
    setFailed(null)
    setLoading(true)
  }
  const go = (typed: string) => {
    const address = typed.trim()
    if (!address) return
    sets(address, { again: readable(address) === readable(tab?.address ?? '') })
    send({ type: 'go', address })
    toPage()
  }
  const newTab = (address?: string) => {
    if (address) sets(address, { inNew: true })
    else arrived()
    send(address ? { type: 'newTab', address } : { type: 'newTab' })
  }
  // The empty page a tab starts on is no step of its history.
  const near = (by: 1 | -1) => { const s: Step | undefined = steps.entries[steps.at + by]; return s && !blank(s.address) ? s : null }
  const goes = (to: Step | null, message: object) => { if (to) { sets(to.address, { again: to.address === tab?.address }); send(message) } }
  const reload = () => {
    // One that never opened is sent where it was going: there is nothing of it to load again.
    if (failed && failed.tab === front) return go(failed.address)
    if (!tab || blank(tab.address)) return
    sets(tab.address, { again: true })
    send({ type: 'reload' })
  }
  const activate = (id: string) => { arrived(); setSaid({ tabs, front: id }); send({ type: 'activate', id }) }
  const closeTab = (id: string) => {
    const t = tabs.find((x) => x.id === id)
    if (t) wasClosed(owner, t)
    send({ type: 'closeTab', id })
  }

  return {
    owner, own, canvas, view, keys, meta, scroll, state, problem, tabs, front, tab, loading, password, cursor, turn, asksFiles, wants, zoom, finding, there, downloads, steps, canBack: Boolean(near(-1)), canForward: Boolean(near(1)),
    /** The page in front that did not open. */
    failed: failed && failed.tab === front ? failed : tab && broken(tab.address) && !loading ? { tab: tab.id, address: '', said: '' } : null,
    send, toPage, go, newTab, closeTab, reload,
    again: () => setRound((r) => r + 1),
    back: () => goes(near(-1), { type: 'back' }),
    forward: () => goes(near(1), { type: 'forward' }),
    goTo: (to: Step) => goes(to, { type: 'goTo', id: to.id }),
    stop: () => { arrived(); send({ type: 'stop' }) },
    activate,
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
/** The page the person was on last in each place: the same one shown again is not another visit. */
const lastOn = new Map<string, string>()
/** What the core says of a page the browser went to and did not get; other refusals leave it where it was. */
const LEFT = /could not be opened|did not answer in time|not its own/
const whatIs = (t: TabFacts | undefined) => (t ? `${t.address} ${t.title}` : '')
const sentence = (words: string) => `${words.charAt(0).toUpperCase()}${words.slice(1)}${/[.!?]$/.test(words) ? '' : '.'}`

type Said =
  | { type: 'tabs'; tabs: TabFacts[]; front: string | null }
  | { type: 'problem' | 'dialog'; message: string }
  | { type: 'turn'; turn: Turn }
  | { type: 'cursor'; cursor: string }
  | { type: 'focus'; password: boolean }
  | { type: 'files'; mode: string | null }
  | { type: 'wants'; hosts: string[] }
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
    // A model asks for other sign-ins, too.
    return onCoreEvent('browser.profile', (e) => { if (e.subject === owner) read() })
  }, [owner, own])
  const profile = own ? owner.slice('person:'.length) : chosen
  return {
    profile,
    profiles: profiles?.length ? profiles : profile ? [{ id: profile, name: nameOf(profiles, profile), private: profile === 'private', size: 0, created_at: 0 }] : [],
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
