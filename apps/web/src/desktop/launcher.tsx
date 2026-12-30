/* The one search across all of Demido, and the launcher (DECISIONS I29, I38). Ctrl+K, or the button on the dock. With no
   words: every app, and what to go on with. With words: at once what the window knows (apps, settings, sessions by
   name), and as the core answers, everything Demido keeps; the best first, then each kind under its heading, and last
   the words as they are for Demido. The words stay with the keys: arrows choose, Enter opens, Tab looks through one kind
   alone, Esc closes. What is chosen stays chosen, and where it is, when a later answer comes in. */
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from 'react'
import { create } from 'zustand'
import { ArrowRight, AudioLines, CornerDownLeft, MessageSquare, MonitorDown, Moon, Pin, Search, SquareDashedMousePointer, SquarePen, Sun, X, type LucideIcon } from 'lucide-react'
import { ask, useNow } from '@/data/desk'
import { pieces } from '@/data/find'
import { firstModel } from '@/data/model-choices'
import { useOwnServers } from '@/data/own-servers'
import { useProviders } from '@/data/providers'
import { newSession, useReal } from '@/data/real-sessions'
import { useSearchAll, type Answer } from '@/data/search-all'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { askAbout } from '@/data/about'
import { useAskModel } from '@/features/sessions/ask-beside'
import { useEverySetting } from '@/features/settings'
import { BUILT_IN } from '@/features/tools/built-in'
import { ContextMenu, Icon, type MenuEntry } from '@/ui'
import { count, longTime, shortTime } from '@/ui/format'
import { startPointing } from './change-this'
import { useHasCore } from './demido'
import { counts, grouped, KINDS, kindNamed, kindOf, ownRows, still, together, ways, type Doing, type Kind, type More, type Row, type Shown } from './found'
import { showDesktop } from './store'
import './launcher.css'

export interface Launch { key: string; app: string; title: string; icon: LucideIcon; path: string }
/** `words`: what is searched for as it opens. */
export const useLauncher = create<{ shown: boolean; words: string }>(() => ({ shown: false, words: '' }))
export const showLauncher = (shown: boolean, words = '') => useLauncher.setState({ shown, words })

/** Where something opens: in its app's window, or in another one, with what its screen is told beside the address. */
export type Go = (path: string, how: { fresh?: boolean; state?: unknown }) => void

/** What else people call each app, so that it is found by their word for it. */
export const ALSO: Record<string, string> = {
  sessions: 'chat ask talk assistant ai conversation history', schedules: 'reminder calendar timer automation every day task', files: 'folder documents explorer finder pictures downloads',
  vault: 'notes obsidian markdown wiki journal diary', models: 'ai llm download gguf hugging face memory gpu', tools: 'skills mcp plugins extensions servers', characters: 'persona role assistant avatar',
  voice: 'talk speak microphone dictation read aloud sound', browser: 'web internet search google site page', email: 'mail gmail inbox outlook post letters', 'messages/whatsapp': 'chat messages text call',
  'messages/telegram': 'chat messages text call', 'messages/discord': 'chat server channel messages call', markets: 'stocks shares crypto trading charts prices money tradingview', apps: 'own apps make build programs widgets',
  providers: 'claude openai gemini api key account cloud plan', setup: 'server remote phone runtime install start', changes: 'undo history window customise changed', updates: 'version upgrade new', signin: 'password lock account phone', settings: 'preferences options wallpaper theme dark light colour text size layout dock',
}

/** The apps that hold each kind, by the start of their keys: what a search of one kind offers before there are words. */
const HOME: Record<Kind, string> = { apps: '', settings: 'settings', sessions: 'sessions', chats: 'messages/', mail: 'email', notes: 'vault', files: 'files', models: 'models', characters: 'characters', schedules: 'schedules', tools: 'tools', pages: 'browser' }

/** An answer that comes later than this leaves what is shown where it is: by then it is being read. */
const READ_AFTER_MS = 350
/** Enter pressed before anything was found waits this long for the answer. */
const WAIT_MS = 1500

/** Words that are for Demido rather than for a search: a question, or a sentence. */
export const isAsked = (words: string) => /\?\s*$/.test(words) || words.split(/\s+/).length > 5

/** The words found, marked. */
export function Marked({ text, words, near }: { text: string; words: string; near?: readonly string[] }) {
  return <>{pieces(text, words, near).map(([t, hit], i) => (hit ? <mark key={i}>{t}</mark> : t))}</>
}

/** What is done from here, without a place of its own. */
function useDoings(desktop: boolean, go: Go): Doing[] {
  const theme = useSetting<string>('appearance.theme', 'system')
  const dark = theme === 'dark' || (theme !== 'light' && window.matchMedia('(prefers-color-scheme: dark)').matches)
  return useMemo(() => [
    { id: 'session', name: 'New session', hint: 'Ctrl+Shift+O', words: 'start begin new chat talk conversation', icon: SquarePen, run: () => void newSession(firstModel()).then((id) => { if (id) go(`/sessions/${id}`, { fresh: true }) }) },
    { id: 'talk', name: 'Talk with Demido', words: 'voice speak microphone mode aloud', icon: AudioLines, run: () => go('/voice/talk', {}) },
    { id: 'theme', name: dark ? 'Light theme' : 'Dark theme', words: 'mode switch turn bright night day white black', icon: dark ? Sun : Moon, run: () => setSetting('appearance.theme', dark ? 'light' : 'dark') },
    { id: 'change', name: 'Change this window', hint: 'Ctrl+Shift+E', words: 'customise point edit move button layout design', icon: SquareDashedMousePointer, run: startPointing },
    ...(desktop ? [{ id: 'desktop', name: 'Show the desktop', hint: 'Ctrl+Alt+D', words: 'hide minimize all windows home screen', icon: MonitorDown, run: showDesktop }] : []),
  ], [dark, desktop, go])
}

/** What the search finds for some words, from the window and from the core. */
export function useFound(words: string, only: Kind | null, all: readonly Launch[], doings: readonly Doing[], how: { deep?: boolean; again?: number } = {}) {
  const hasCore = useHasCore()
  const sessions = useReal((s) => s.list)
  const elsewhere = useProviders((s) => s.providers), servers = useOwnServers((s) => s.servers)
  const providers = useMemo(() => [...(elsewhere ?? []), ...(servers ?? []).map((s) => ({ id: `own/${s.id}`, name: s.name, chosen: s.models.filter((m) => m.facts.chosen).map((m) => ({ id: m.facts.id, name: m.name })) }))], [elsewhere, servers])
  const settings = useEverySetting()
  const part = only && kindOf(only).part
  const parts = useMemo(() => (!hasCore ? [] : only ? (part ? [part] : []) : null), [hasCore, only, part])
  const found = useSearchAll(words, parts, { ...how, most: only ? 50 : 5 })
  const own = useMemo(() => (words ? ownRows(words, { apps: all, also: ALSO, settings, tools: BUILT_IN, providers, sessions: sessions ?? [], doings }) : []), [words, all, settings, providers, sessions, doings])
  const now = found.words === words
  // The answer to the words of a moment ago, as far as it still holds, until there is one to these.
  const rows = useMemo(() => {
    const rows = together(own, found.names, found.all, !parts || parts.length ? Boolean(found.failed) : true)
    return now ? rows : rows.filter((r) => own.some((o) => o.key === r.key) || (words && still(r, words)))
  }, [own, found, now, words, parts])
  const answer: Answer | null = now ? (found.all ?? found.names) : null
  return { rows, answer, named: now && Boolean(found.names ?? found.all), done: parts?.length === 0 || (now && Boolean((how.deep === false ? found.names : found.all) ?? found.failed)), failed: now ? found.failed : null }
}

/** One thing found: where it is, when, with the words marked. `kinds`: what it is too, where that is not said above it. */
export function FoundRow({ row, words, kinds, ...on }: { row: Row; words: string; kinds?: boolean } & React.ButtonHTMLAttributes<HTMLButtonElement>) {
  const about = [kinds && row.is !== row.where && row.is, row.where].filter(Boolean).join(' · ')
  return (
    <button type="button" className="found" {...on}>
      <span className="found__lead"><Icon icon={row.icon} /></span>
      <span className="found__text">
        <b><Marked text={row.title} words={words} near={row.near} /></b>
        {(about || row.text) && <small>{about && <Marked text={about} words={row.kind === 'mail' || row.kind === 'files' ? words : ''} />}{about && row.text && ' · '}{row.text && <Marked text={row.text} words={words} />}</small>}
      </span>
      {row.at ? <time className="found__when" title={longTime(row.at)}>{shortTime(row.at)}</time> : null}
    </button>
  )
}

type Option = { key: string; row?: Row; way?: More; app?: Launch }
const ASK = 'ask'

export function Launcher({ all, pinnedKeys = [], menu = () => [], onOpen, onDrag, foot, go, desktop = true }: {
  all: Launch[]; pinnedKeys?: string[]; menu?: (e: Launch) => MenuEntry[]; onOpen: (e: Launch) => void; onDrag?: (e: ReactPointerEvent<HTMLElement>, entry: Launch) => void; foot?: ReactNode; go: Go
  /** Among the windows of the desktop; in the classic view there is one place, and nothing opens in another. */
  desktop?: boolean
}) {
  const [text, setText] = useState(() => useLauncher.getState().words)
  const [only, setOnly] = useState<Kind | null>(null)
  const [about, setAbout] = useState<Row | null>(null)
  const [chosen, setChosen] = useState<{ of: string; key: string } | null>(null)
  const [again, setAgain] = useState(0)
  const [waits, setWaits] = useState<{ of: string; fresh: boolean } | null>(null)
  const [asking, setAsking] = useState(false)
  const unread = useNow((s) => s.now?.unread)
  const recent = useNow((s) => s.now?.recent)
  const hasCore = useHasCore()
  const [models, model] = useAskModel()
  const doings = useDoings(desktop, go)
  const box = useRef<HTMLDivElement>(null)
  const input = useRef<HTMLInputElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const room = useRef<HTMLDivElement>(null)
  const back = useRef(document.activeElement as HTMLElement | null)
  const words = text.trim()
  const seeking = about ? '' : words
  const { rows, answer, named, done, failed } = useFound(seeking, only, all, doings, { again })

  /* ───────── what is shown ───────── */

  const of = `${only ?? ''}\n${words}`
  // What was shown for these words already, once it is being read: that stays where it is.
  const kept = useRef<{ of: string; shown: Shown; named: boolean; since: number } | null>(null)
  const was = kept.current?.of === of ? kept.current : null
  const firm = was && (was.named || chosen?.of === of || performance.now() - was.since > READ_AFTER_MS) ? was : null
  const groups = seeking ? grouped(rows, only, firm?.shown ?? null) : []
  const drawn = groups.map((g) => ({ ...g, ways: g.id === 'best' || g.id === 'do' ? [] : ways(g.id, words, g.rows.length + (groups[0].id === 'best' ? groups[0].rows.filter((r) => r.kind === g.id).length : 0), rows, answer, only === g.id) }))
  /** The kind named by the first word: "mail lisbon". */
  const [first = '', ...rest] = words.split(/\s+/)
  const said = only ? null : kindNamed(first)
  if (seeking && done && !groups.length && said && rest.length) drawn.push({ id: said, title: kindOf(said).title, rows: [], ways: [{ key: `only:${said}`, label: `Look for “${rest.join(' ')}” only in ${kindOf(said).say}`, only: said }] })
  // The mail on its server is worth a word where nothing else was found, and where mail is what is looked for.
  if (seeking && done && !drawn.some((g) => g.id === 'mail') && (only === 'mail' || !groups.length)) {
    const server = ways('mail', words, 0, rows, answer)
    if (server.length) drawn.push({ id: 'mail', title: kindOf('mail').title, rows: [], ways: server })
  }
  const tiles = !about && !seeking && (!only || only === 'apps') ? all : []
  const homes = !about && !seeking && only && only !== 'apps' ? all.filter((e) => e.key.startsWith(HOME[only])) : []
  const lately = !about && !seeking && (!only || only === 'sessions') ? (recent ?? []).slice(0, 4) : []
  const canAsk = about ? Boolean(words && model) : Boolean(words && hasCore)
  const options: Option[] = [
    ...tiles.map((app) => ({ key: `tile:${app.key}`, app })), ...homes.map((app) => ({ key: `tile:${app.key}`, app })),
    ...lately.map((s): Option => ({ key: `lately:${s.session}`, row: { key: `session:${s.session}`, kind: 'sessions', is: 'Session', icon: MessageSquare, title: s.title, at: s.at, score: 0, path: `/sessions/${s.session}` } })),
    ...drawn.flatMap((g) => [...g.rows.map((row) => ({ key: row.key, row })), ...g.ways.map((way) => ({ key: way.key, way }))]),
    ...(canAsk ? [{ key: ASK }] : []),
  ]

  /* ───────── what is chosen ───────── */

  // With nothing found yet, nothing is: neither a hit nor "Ask" may take the other's place under an Enter on its way.
  // A question is for Demido, whatever else is found; so are words that are nowhere. The rest is one arrow away.
  const nowhere = !groups.length && only !== 'mail' && !(said && rest.length)
  const start = canAsk && seeking && (isAsked(words) || (done && nowhere)) ? ASK : options[0]?.key === ASK && !about && !done ? null : (options[0]?.key ?? null)
  const has = (key: string | null | undefined) => (key && options.some((o) => o.key === key) ? key : null)
  const at = (chosen?.of === of ? has(chosen.key) : null) ?? start
  const n = options.findIndex((o) => o.key === at)
  const current: Option | undefined = options[n]
  useLayoutEffect(() => {
    kept.current = seeking ? { of, named: named || done, since: was?.since ?? performance.now(), shown: { best: groups.find((g) => g.id === 'best')?.rows.map((r) => r.key) ?? [], keys: groups.flatMap((g) => g.rows.map((r) => r.key)) } } : null
  })
  const byKey = useRef(false)
  const choose = (key: string, keyed = false) => { byKey.current = keyed; if (key !== at || chosen?.of !== of) setChosen({ of, key }) }

  // What is chosen stays where it is on the screen when more is found above it. `anchor`: where it was drawn last.
  const anchor = useRef<{ of: string; key: string | null; top: number } | null>(null)
  const topOf = () => box.current?.querySelector('[aria-selected="true"]')?.getBoundingClientRect().top ?? 0
  useLayoutEffect(() => {
    const el = list.current
    if (!el || !room.current) return
    const before = anchor.current
    if (before?.of !== of) { room.current.style.blockSize = ''; el.scrollTop = 0 }
    else if (before.key === at && at && at !== ASK) {
      const moved = topOf() - before.top
      if (Math.abs(moved) > 0.5) {
        const want = el.scrollTop + moved
        const short = want - (el.scrollHeight - el.clientHeight)
        if (short > 0) room.current.style.blockSize = `${room.current.offsetHeight + short}px`
        el.scrollTop = want
      }
    }
    if (byKey.current) { byKey.current = false; box.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }) }
    anchor.current = { of, key: at, top: topOf() }
  })

  /* ───────── what is done ───────── */

  // Closed by a press anywhere else; the keys go back to where they were, unless something took them.
  useEffect(() => {
    const away = (e: PointerEvent) => { const t = e.target as Element; if (!box.current?.contains(t) && !t.closest('[data-launcher], .d-menu')) showLauncher(false) }
    window.addEventListener('pointerdown', away, true)
    return () => { window.removeEventListener('pointerdown', away, true); if (document.activeElement === document.body) (back.current ?? document.querySelector<HTMLElement>('.win[data-front]'))?.focus?.() }
  }, [])

  const askIt = async () => {
    if (!about?.about) { showLauncher(false); void ask(words); return }
    if (asking) return
    setAsking(true)
    try {
      const id = await askAbout(about.about, words, model)
      showLauncher(false)
      go(`/sessions/${id}`, {})
    } catch (e) {
      toast(`Not asked. ${(e as Error).message}`, undefined, 'task-failed')
      setAsking(false)
    }
  }
  const run = (o: Option, fresh = false) => {
    if (o.key === ASK) return void askIt()
    if (o.way?.only) return turn(o.way.only)
    // The keys go to what is opened, not back to the box to ask Demido in, which would keep them (`keyboard.ts`).
    if (back.current?.closest('[data-askbox]')) back.current = null
    showLauncher(false)
    const app = o.app ?? (o.row?.app ? all.find((e) => e.key === o.row!.app) : undefined)
    if (app && !fresh) return onOpen(app)
    if (app) return go(app.path, { fresh })
    if (o.way?.path) return go(o.way.path, { fresh, state: {} })
    if (o.row?.run) return o.row.run()
    // Asked for anew each time: a screen that is at this place already is told again.
    if (o.row?.path) go(o.row.path, { fresh, state: { ...(o.row.state as object | undefined), asked: Date.now() } })
  }
  // Enter came before there was anything to open: it is for the first that comes, or for Demido when nothing does.
  useEffect(() => {
    if (!waits) return
    if (waits.of !== of) { setWaits(null); return }
    const first = options.find((o) => o.key === start)
    if (first || done) { setWaits(null); if (first) run(first, waits.fresh); return }
    const t = setTimeout(() => { setWaits(null); if (canAsk) void askIt() }, WAIT_MS)
    return () => clearTimeout(t)
  }) // eslint-disable-line react-hooks/exhaustive-deps

  const narrow = (kind: Kind | null) => { setOnly(kind); setAbout(null); setChosen(null); input.current?.focus() }
  /** What was searched for before something was asked about: there again on the way back. */
  const from = useRef('')
  const askAboutRow = (row: Row | undefined) => { if (row?.about && hasCore) { from.current = text; setAbout(row); setText(''); setChosen(null); input.current?.focus() } }
  const leaveAbout = () => { setAbout(null); setText(from.current); input.current?.focus() }

  // How many of each kind. While one is looked through, the others keep what a search of everything said of these words.
  const wide = useRef<{ words: string; amount: Map<Kind, number> } | null>(null)
  const here = seeking ? counts(rows, answer) : null
  const amount = here && only ? new Map(wide.current?.words === words ? wide.current.amount : []).set(only, here.get(only) ?? 0) : here
  useEffect(() => { if (here && !only) wide.current = { words, amount: here } })
  // The kinds there is something of; all of them while that is not known.
  const chips = KINDS.filter((k) => k.id === only || (amount && (!only || amount.size > 1) ? (amount.get(k.id) ?? 0) > 0 : k.id !== 'apps'))
  /** What Tab does next: the kind named by the first word, or that of what is chosen; then one after the other. */
  const next = (before = false): Kind | null => {
    if (!only) return before ? (chips.at(-1)?.id ?? null) : (said ?? (current?.row && seeking ? current.row.kind : chips[0]?.id) ?? null)
    const i = chips.findIndex((k) => k.id === only) + (before ? -1 : 1)
    return chips[i]?.id ?? null
  }
  const turn = (to: Kind | null) => { if (said && to === said) setText(rest.join(' ')); narrow(to) }

  // In a small window the kinds go on past its edge: the one looked through is brought into sight.
  useEffect(() => { box.current?.querySelector('.launcher__kinds [aria-pressed="true"]')?.scrollIntoView?.({ block: 'nearest', inline: 'center' }) }, [only])

  /** Up and down go by the rows as they are drawn: however many tiles are in one. */
  const row = (down: boolean) => {
    const els = [...(box.current?.querySelectorAll<HTMLElement>('[role="option"]') ?? [])]
    const now = els[n]?.getBoundingClientRect()
    if (!now) return
    const mid = now.left + now.width / 2
    const others = els.map((el, i) => ({ i, r: el.getBoundingClientRect() })).filter(({ r }) => (down ? r.top > now.top + 4 : r.top < now.top - 4))
    if (!others.length) return
    const to = down ? Math.min(...others.map((x) => x.r.top)) : Math.max(...others.map((x) => x.r.top))
    const near = others.filter((x) => Math.abs(x.r.top - to) < 4).sort((x, y) => Math.abs(x.r.left + x.r.width / 2 - mid) - Math.abs(y.r.left + y.r.width / 2 - mid))[0]
    choose(options[near.i].key, true)
  }
  const step = (by: number) => { if (options.length) choose(options[n < 0 ? (by > 0 ? 0 : options.length - 1) : (n + by + options.length) % options.length].key, true) }
  /** To the first of the next kind, or of the one before. */
  const heading = (by: number) => {
    const firsts = [...drawn.map((g) => g.rows[0]?.key ?? g.ways[0]?.key), ...(canAsk ? [ASK] : [])].map((k) => options.findIndex((o) => o.key === k))
    const to = by > 0 ? firsts.find((i) => i > n) : [...firsts].reverse().find((i) => i < n)
    if (to !== undefined) choose(options[to].key, true)
  }
  const keys = (e: ReactKeyboardEvent) => {
    if (e.nativeEvent.isComposing || e.keyCode === 229) return
    const typed = Boolean(text)
    const does: (() => void) | undefined = ({
      ArrowDown: () => (seeking || about ? step(1) : row(true)), ArrowUp: () => (seeking || about ? step(-1) : row(false)),
      // Left and right move among the apps while there are no words for them to move in.
      ArrowRight: typed ? undefined : () => step(1), ArrowLeft: typed ? undefined : () => step(-1),
      PageDown: () => heading(1), PageUp: () => heading(-1),
      Enter: () => { if (e.altKey) askAboutRow(current?.row); else if (current) run(current, desktop && (e.ctrlKey || e.metaKey)); else if (words) setWaits({ of, fresh: desktop && (e.ctrlKey || e.metaKey) }) },
      Tab: () => { if (!about) turn(next(e.shiftKey)) },
      Backspace: typed || !(about || only) ? undefined : () => (about ? leaveAbout() : narrow(null)),
      Escape: () => (about ? leaveAbout() : only ? narrow(null) : showLauncher(false)),
    } as Record<string, (() => void) | undefined>)[e.key]
    if (does) { e.preventDefault(); e.stopPropagation(); does() }
  }

  /* ───────── drawn ───────── */

  const option = (o: Option) => ({ id: `launch-${options.indexOf(o)}`, role: 'option' as const, 'aria-selected': o.key === at, tabIndex: -1, onPointerMove: () => choose(o.key), onClick: (e: React.MouseEvent) => run(o, desktop && (e.ctrlKey || e.metaKey)) })
  const find = (key: string) => options.find((o) => o.key === key)!
  const menuOf = (r: Row): MenuEntry[] => {
    const app = r.app ? all.find((e) => e.key === r.app) : undefined
    if (app) return menu(app)
    if (!r.path) return []
    const o: Option = { key: r.key, row: r }
    return [
      { label: 'Open', hint: 'Enter', onSelect: () => run(o) },
      ...(desktop ? [{ label: 'Open in another window', hint: 'Ctrl+Enter', onSelect: () => run(o, true) }] : []),
      ...(r.about && hasCore ? [{ label: 'Ask Demido about it…', hint: 'Alt+Enter', onSelect: () => askAboutRow(r) }] : []),
    ]
  }
  const tile = (e: Launch) => {
    const news = unread?.[e.app === 'email' ? 'mail' : e.key.replace('messages/', '')] ?? 0
    return (
      <ContextMenu key={e.key} items={menu(e)}>
        <button type="button" className="launcher__app" {...option(find(`tile:${e.key}`))} onPointerDown={(ev) => onDrag?.(ev, e)}>
          <span className="launcher__icon"><Icon icon={e.icon} size="lg" />{news > 0 && <span className="dock__n">{news > 99 ? '99+' : news}</span>}</span>
          <span className="launcher__name">{e.title}</span>
          {pinnedKeys.includes(e.key) && <span className="launcher__pin" title="On the dock"><Icon icon={Pin} size="sm" /></span>}
        </button>
      </ContextMenu>
    )
  }
  const foundRow = (r: Row, key: string, kinds: boolean) => {
    const app = r.app ? all.find((e) => e.key === r.app) : undefined
    return <ContextMenu key={key} items={menuOf(r)}><FoundRow row={r} words={words} kinds={kinds} {...option(find(key))} onPointerDown={app && onDrag ? (ev) => onDrag(ev, app) : undefined} /></ContextMenu>
  }
  const total = only ? (amount?.get(only) ?? 0) : [...(amount?.values() ?? [])].reduce((a, b) => a + b, 0)
  const missed = [...new Set((answer?.missed ?? []).map((m) => `${KINDS.find((k) => k.part === m.part)?.title ?? m.part}: ${m.why}`))]
  const hint = about ? 'Ask about it' : only ? `Search ${only === 'chats' ? 'WhatsApp, Telegram and Discord' : kindOf(only).say}` : 'Search everything, or ask'
  const status = asking ? 'Showing it to the model…' : about ? '' : !seeking ? '' : !done ? 'Looking…' : failed ? '' : `${count(total)} found${only ? `, only ${kindOf(only).say}` : ''}`
  const to = about ? null : next()
  return (
    <>
    <div className="launcher__veil" aria-hidden="true" />
    <div ref={box} className="launcher" role="dialog" aria-label="Search" data-words={seeking ? '' : undefined} onKeyDown={keys}>
      <label className="launcher__search">
        <Icon icon={Search} />
        {about && <span className="launcher__about"><Icon icon={about.icon} size="sm" /><span>{about.title}</span></span>}
        <input ref={input} autoFocus type="text" value={text} placeholder={hint} aria-label={about ? `Ask about ${about.title}` : hint} role="combobox" aria-expanded="true" aria-controls="launcher-list" aria-autocomplete="list" aria-activedescendant={n >= 0 ? `launch-${n}` : undefined} autoComplete="off" spellCheck={false} readOnly={asking} onChange={(e) => setText(e.target.value)} />
        {(text || only || about) && <button type="button" className="launcher__clear" aria-label="Clear" tabIndex={-1} onClick={() => { setText(''); narrow(null) }}><Icon icon={X} size="sm" /></button>}
      </label>
      {!about && (seeking || only) && (
        <div className="launcher__kinds" role="group" aria-label="What to look through">
          <button type="button" tabIndex={-1} aria-pressed={!only} onClick={() => narrow(null)}>Everything</button>
          {chips.map((k) => <button key={k.id} type="button" tabIndex={-1} aria-pressed={k.id === only} onClick={() => narrow(k.id === only ? null : k.id)}>{k.title}{amount && (amount.get(k.id) ?? 0) > 0 && <span>{count(amount.get(k.id)!)}</span>}</button>)}
        </div>
      )}
      <div className="launcher__list" id="launcher-list" role="listbox" aria-label={only ? kindOf(only).title : 'What was found'}>
        <div className="launcher__found" ref={list} role="presentation" onScroll={() => { if (anchor.current) anchor.current.top = topOf() }}>
          {tiles.length > 0 && <div className="launcher__apps" role="group" aria-label="Apps">{tiles.map(tile)}</div>}
          {homes.map((e) => <button key={e.key} type="button" className="found" {...option(find(`tile:${e.key}`))}><span className="found__lead"><Icon icon={e.icon} /></span><span className="found__text"><b>Open {e.title}</b></span></button>)}
          {lately.length > 0 && <div role="group" aria-labelledby="launch-of-lately"><h2 className="desk-label" id="launch-of-lately">Go on with</h2>{lately.map((s) => { const o = find(`lately:${s.session}`); return foundRow(o.row!, o.key, false) })}</div>}
          {drawn.map((g) => (
            <div key={g.id} role="group" aria-labelledby={`launch-of-${g.id}`}>
              <h2 className="desk-label" id={`launch-of-${g.id}`}>{g.title}</h2>
              {g.rows.map((r) => foundRow(r, r.key, g.id === 'best'))}
              {g.ways.map((w) => <button key={w.key} type="button" className="found found--way" {...option(find(w.key))}><span className="found__lead"><Icon icon={ArrowRight} /></span><span className="found__text"><b>{w.label}</b>{w.where && <small>{w.where}</small>}</span></button>)}
            </div>
          ))}
          {seeking && done && !groups.length && !failed && <p className="launcher__none">{only ? `Nothing in ${kindOf(only).title.toLowerCase()} has “${words}”.` : `Nothing Demido keeps has “${words}”.`}{only && <> <button type="button" tabIndex={-1} onClick={() => narrow(null)}>Search everything</button></>}</p>}
          {about && (models.length ? <p className="launcher__none">{words ? '' : `Ask something about this ${about.is.toLowerCase()}. `}The answer is in a session of its own{model ? `, from ${models.find((m) => m.id === model)?.label ?? model}` : ''}.</p> : <p className="launcher__none">There is no model to ask. <button type="button" tabIndex={-1} onClick={() => { showLauncher(false); go('/models', {}) }}>Choose one</button></p>)}
          {(failed || missed.length > 0) && <p className="launcher__none" role="status">{failed ? `Only what this window knows was searched. ${failed}` : missed.join(' ')} <button type="button" tabIndex={-1} onClick={() => { setAgain((x) => x + 1); input.current?.focus() }}>Try again</button></p>}
          <div ref={room} aria-hidden="true" />
        </div>
        {canAsk && <button type="button" className="found launcher__ask" {...option(find(ASK))}><span className="found__lead"><Icon icon={CornerDownLeft} /></span><span className="found__text"><b>{about ? `Ask: “${words}”` : `Ask Demido: “${words}”`}</b></span></button>}
      </div>
      {(seeking || about || only) && (
        <div className="launcher__keys">
          <span className="launcher__status" role="status">{status}</span>
          {about && <button type="button" tabIndex={-1} onClick={leaveAbout}>Back <kbd className="d-kbd">Esc</kbd></button>}
          {!about && current?.row?.about && hasCore && <button type="button" tabIndex={-1} onClick={() => askAboutRow(current.row)}>Ask about it <kbd className="d-kbd">Alt ↵</kbd></button>}
          {desktop && current && (current.row?.path ?? current.way?.path ?? current.app) && <button type="button" tabIndex={-1} onClick={() => run(current, true)}>Another window <kbd className="d-kbd">Ctrl ↵</kbd></button>}
          {!about && (to || only) && <button type="button" tabIndex={-1} onClick={() => turn(to)}>{to ? `Only ${kindOf(to).say}` : 'Everything'} <kbd className="d-kbd">Tab</kbd></button>}
        </div>
      )}
      {foot && !seeking && !about && !only && <div className="launcher__foot">{foot}</div>}
    </div>
    </>
  )
}
