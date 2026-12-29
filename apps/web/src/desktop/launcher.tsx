/* The launcher (DECISIONS I29; the owner, 2026-12-29: "I think we might need an app launcher....it would be especially
   useful on small screens"): every app, found by its name or by what a person would call it, and the sessions by their
   titles. Ctrl+K, or the button on the dock. The words stay with the keys: arrows choose, Enter opens, Esc closes. */
import { useEffect, useMemo, useRef, useState, type ReactNode, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent } from 'react'
import { create } from 'zustand'
import { CornerDownLeft, MessageSquare, Pin, Search, type LucideIcon } from 'lucide-react'
import { ask, useNow } from '@/data/desk'
import { answers } from '@/data/find'
import { useReal } from '@/data/real-sessions'
import { ContextMenu, Icon, type MenuEntry } from '@/ui'
import { useHasCore } from './demido'
import { open } from './store'

export interface Launch { key: string; app: string; title: string; icon: LucideIcon; path: string }
export const useLauncher = create<{ shown: boolean }>(() => ({ shown: false }))
export const showLauncher = (shown: boolean) => useLauncher.setState({ shown })

/** What else people call each app, so that it is found by their word for it. */
const ALSO: Record<string, string> = {
  sessions: 'chat ask talk assistant ai conversation history', schedules: 'reminder calendar timer automation every day task', files: 'folder documents explorer finder pictures downloads',
  vault: 'notes obsidian markdown wiki journal diary', models: 'ai llm download gguf hugging face memory gpu', tools: 'skills mcp plugins extensions servers', characters: 'persona role assistant avatar',
  voice: 'talk speak microphone dictation read aloud sound', browser: 'web internet search google site page', email: 'mail gmail inbox outlook post letters', 'messages/whatsapp': 'chat messages text call',
  'messages/telegram': 'chat messages text call', 'messages/discord': 'chat server channel messages call', markets: 'stocks shares crypto trading charts prices money tradingview', apps: 'own apps make build programs widgets',
  providers: 'claude openai gemini api key account cloud plan', setup: 'server remote phone runtime install start', changes: 'undo history window customise changed', updates: 'version upgrade new', signin: 'password lock account phone', settings: 'preferences options wallpaper theme dark light colour text size layout dock',
}

export function Launcher({ all, pinnedKeys, menu, onOpen, onDrag, foot }: { foot?: ReactNode; all: Launch[]; pinnedKeys: string[]; menu: (e: Launch) => MenuEntry[]; onOpen: (e: Launch) => void; onDrag: (e: ReactPointerEvent<HTMLElement>, entry: Launch) => void }) {
  const [text, setText] = useState('')
  const [at, setAt] = useState(0)
  const sessions = useReal((s) => s.list)
  const wins = useNow((s) => s.now?.unread)
  const hasCore = useHasCore()
  const box = useRef<HTMLDivElement>(null)
  const back = useRef(document.activeElement as HTMLElement | null)
  const words = text.trim()
  const apps = useMemo(() => {
    if (!words) return all
    return all.map((e) => ({ e, n: answers(words, e.title, ALSO[e.key] ?? ALSO[e.app] ?? '') })).filter((x) => x.n).sort((x, y) => y.n - x.n).map((x) => x.e)
  }, [all, words])
  const talks = useMemo(() => (words ? (sessions ?? []).filter((s) => answers(words, s.title, '')).slice(0, 6) : []), [sessions, words])
  const count = apps.length + talks.length + (words && hasCore ? 1 : 0)
  useEffect(() => setAt(0), [words])
  useEffect(() => { box.current?.querySelector(`[data-n='${at}']`)?.scrollIntoView({ block: 'nearest' }) }, [at])
  // Closed by a press anywhere else; the keys go back to where they were, unless something took them.
  useEffect(() => {
    const away = (e: PointerEvent) => { const t = e.target as Element; if (!box.current?.contains(t) && !t.closest('[data-launcher], .d-menu')) showLauncher(false) }
    const from = back.current
    window.addEventListener('pointerdown', away, true)
    return () => { window.removeEventListener('pointerdown', away, true); if (document.activeElement === document.body) from?.focus?.() }
  }, [])
  const run = (n: number) => {
    showLauncher(false)
    if (n < apps.length) onOpen(apps[n])
    else if (n < apps.length + talks.length) open(`/sessions/${talks[n - apps.length].id}`)
    else if (words) void ask(words)
  }
  /** Up and down go by the rows as they are drawn: however many tiles are in one. */
  const row = (down: boolean) => {
    const els = [...(box.current?.querySelectorAll<HTMLElement>('[data-n]') ?? [])]
    const now = els[at]?.getBoundingClientRect()
    if (!now) return
    const mid = now.left + now.width / 2
    const rows = els.map((el, n) => ({ n, r: el.getBoundingClientRect() })).filter(({ r }) => (down ? r.top > now.top + 4 : r.top < now.top - 4))
    if (!rows.length) return
    const next = down ? Math.min(...rows.map((x) => x.r.top)) : Math.max(...rows.map((x) => x.r.top))
    setAt(rows.filter((x) => Math.abs(x.r.top - next) < 4).sort((x, y) => Math.abs(x.r.left + x.r.width / 2 - mid) - Math.abs(y.r.left + y.r.width / 2 - mid))[0].n)
  }
  const keys = (e: ReactKeyboardEvent) => {
    if (e.nativeEvent.isComposing) return
    // Left and right move among the apps while there are no words for them to move in.
    const step = e.key === 'ArrowDown' ? () => row(true) : e.key === 'ArrowUp' ? () => row(false) : !text && e.key === 'ArrowRight' ? () => setAt(Math.min(count - 1, at + 1)) : !text && e.key === 'ArrowLeft' ? () => setAt(Math.max(0, at - 1)) : e.key === 'Enter' ? () => { if (count) run(at) } : e.key === 'Escape' ? () => showLauncher(false) : null
    if (step) { e.preventDefault(); e.stopPropagation(); step() }
  }
  return (
    <div ref={box} className="launcher" role="dialog" aria-label="All apps" onKeyDown={keys}>
      <label className="launcher__search">
        <Icon icon={Search} size="sm" />
        <input autoFocus type="text" value={text} placeholder="Search apps and sessions, or ask" aria-label="Search apps and sessions, or ask" role="combobox" aria-expanded="true" aria-controls="launcher-list" aria-activedescendant={count ? `launch-${at}` : undefined} autoComplete="off" spellCheck={false} onChange={(e) => setText(e.target.value)} />
      </label>
      <div className="launcher__list" id="launcher-list" role="listbox" aria-label="Apps">
        {apps.length > 0 && (
          <div className="launcher__apps">
            {apps.map((e, n) => {
              const unread = wins?.[e.app === 'email' ? 'mail' : e.key.replace('messages/', '')] ?? 0
              return (
                <ContextMenu key={e.key} items={menu(e)}>
                  <button type="button" id={`launch-${n}`} data-n={n} role="option" aria-selected={n === at} tabIndex={-1} className="launcher__app" onPointerDown={(ev) => onDrag(ev, e)} onPointerMove={() => { if (n !== at) setAt(n) }} onClick={() => run(n)}>
                    <span className="launcher__icon"><Icon icon={e.icon} size="lg" />{unread > 0 && <span className="dock__n">{unread > 99 ? '99+' : unread}</span>}</span>
                    <span className="launcher__name">{e.title}</span>
                    {pinnedKeys.includes(e.key) && <span className="launcher__pin" title="On the dock"><Icon icon={Pin} size="sm" /></span>}
                  </button>
                </ContextMenu>
              )
            })}
          </div>
        )}
        {talks.length > 0 && <h2 className="desk-label">Sessions</h2>}
        {talks.map((s, i) => {
          const n = apps.length + i
          return <button key={s.id} type="button" id={`launch-${n}`} data-n={n} role="option" aria-selected={n === at} tabIndex={-1} className="me-need" onPointerMove={() => { if (n !== at) setAt(n) }} onClick={() => run(n)}><span className="me-need__lead"><Icon icon={MessageSquare} size="sm" /></span><span className="me-need__text"><b>{s.title}</b></span></button>
        })}
        {words && hasCore && (
          <button type="button" id={`launch-${count - 1}`} data-n={count - 1} role="option" aria-selected={count - 1 === at} tabIndex={-1} className="me-need launcher__ask" onPointerMove={() => { if (at !== count - 1) setAt(count - 1) }} onClick={() => run(count - 1)}><span className="me-need__lead"><Icon icon={CornerDownLeft} size="sm" /></span><span className="me-need__text"><b>Ask Demido: {words}</b></span></button>
        )}
      </div>
      {foot && <div className="launcher__foot">{foot}</div>}
    </div>
  )
}
