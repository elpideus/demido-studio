/* Themes (DECISIONS I7, research note 45): how Demido looks and how its desktop is shaped. A theme is data: Demido's own
   tokens, for dark, for light or for both; a layout (the dock's side and size, the gap between islands, their radius,
   the title bars, the shadow, the windows a fresh desktop opens with); and, only when the person allowed it, CSS of its
   own. Demido's own themes are here; those the person adds are kept by the core, checked there and again here. */
import { useSyncExternalStore } from 'react'
import { create } from 'zustand'
import { coreGet, onCoreEvent, onMissed } from '@/data/core'
import { setting, useSetting, useSettings } from '@/data/settings'
import { setGap, type Snap } from './store'

export interface Arranged { path: string; snap?: Snap | null; share?: { x: number; y: number; w: number; h: number } | null }
/** Where Demido is on the desktop (DECISIONS I27): at the top of the dock, in the middle of a bar along the bottom, or in
    a panel at the side. */
export type DemidoAt = 'dock' | 'bar' | 'panel'
export const LAYOUT = 'appearance.layout'

export interface ThemeLayout {
  demido?: DemidoAt
  dock?: { side?: 'left' | 'right' | 'bottom' | 'top' | null; size?: number | null }
  gap?: number
  radius?: number
  bar?: { height?: number | null; buttons?: 'left' | 'right' | null }
  shadow?: 'none' | 'soft' | 'deep'
  arrangement?: Arranged[]
}
export interface Theme {
  format: 'demido-theme/1'
  id: string
  name: string
  author?: string
  description?: string
  tokens?: { any?: Record<string, string>; dark?: Record<string, string>; light?: Record<string, string> }
  layout?: ThemeLayout
  css?: string | null
  css_allowed?: boolean
  has_css?: boolean
  /** The wallpaper it names (DECISIONS I12), as the setting writes one; the person's own choice wins. */
  wallpaper?: string | null
}
export interface ThemeSummary { id: string; name: string; author: string; description: string; has_css: boolean; css_allowed: boolean }

/** Demido's own themes, each showing a little of what a theme can move and resize. */
export const BUILT_IN: Theme[] = [
  {
    format: 'demido-theme/1', id: 'islands', name: 'Islands', author: 'Demido Studio',
    description: 'The dock at the side, every window an island of its own with a gap between.',
    layout: { dock: { side: 'left', size: 56 }, gap: 8, radius: 12, bar: { height: 36, buttons: 'right' }, shadow: 'soft', arrangement: [{ path: '/sessions', snap: 'max' }] },
  },
  {
    format: 'demido-theme/1', id: 'dock-below', name: 'Dock below', author: 'Demido Studio',
    description: 'The dock along the bottom, rounder islands, the window buttons on the left, a ground with a little blue in it.',
    tokens: { dark: { '--d-color-bg-sunken': 'oklch(0.155 0.012 255)' }, light: { '--d-color-bg-sunken': 'oklch(0.925 0.01 255)' } },
    layout: { dock: { side: 'bottom', size: 60 }, gap: 10, radius: 16, bar: { height: 38, buttons: 'left' }, shadow: 'deep', arrangement: [{ path: '/sessions', share: { x: 0, y: 0, w: 0.62, h: 1 } }, { path: '/schedules', share: { x: 0.62, y: 0, w: 0.38, h: 1 } }] },
  },
  {
    format: 'demido-theme/1', id: 'tiled', name: 'Tiled', author: 'Demido Studio',
    description: 'No gaps and square corners, compact title bars: windows tiled edge to edge, as in an editor.',
    tokens: { dark: { '--d-color-bg-sunken': 'oklch(0.191 0 0)' }, light: { '--d-color-bg-sunken': 'oklch(0.97 0 0)' } },
    layout: { dock: { side: 'left', size: 48 }, gap: 0, radius: 0, bar: { height: 30, buttons: 'right' }, shadow: 'none', arrangement: [{ path: '/sessions', snap: 'left' }, { path: '/schedules', snap: 'top-right' }, { path: '/models', snap: 'bottom-right' }] },
  },
  {
    format: 'demido-theme/1', id: 'roomy', name: 'Roomy', author: 'Demido Studio',
    description: 'A larger dock, wide gaps, round islands and tall title bars: room around everything.',
    layout: { dock: { side: 'left', size: 72 }, gap: 16, radius: 20, bar: { height: 44, buttons: 'right' }, shadow: 'deep', arrangement: [{ path: '/sessions', snap: 'max' }] },
  },
]

/* ───────── the same checks as the core's ───────── */
const tokenName = /^--d-[a-z0-9-]{1,60}$/
export function tokenValueOk(value: string): boolean {
  return value.length > 0 && value.length <= 200 && !/[;{}<>\\@\u0000-\u001f]/.test(value) && !/url\(|\/\*|expression|javascript:/i.test(value)
}
const within = (n: unknown, lo: number, hi: number): number | undefined => (typeof n === 'number' && Number.isFinite(n) && n >= lo && n <= hi ? n : undefined)
const oneOf = <T extends string>(v: unknown, words: readonly T[]): T | undefined => (words.includes(v as T) ? (v as T) : undefined)
const SNAPS = ['left', 'right', 'top-left', 'top-right', 'bottom-left', 'bottom-right', 'max'] as const

/** A theme as given, with only what is right in it: what is wrong is left out, so a theme never breaks the window. */
export function checked(t: Theme): Theme {
  const tokens: Theme['tokens'] = {}
  for (const scheme of ['any', 'dark', 'light'] as const) {
    const set = t.tokens?.[scheme]
    if (set && typeof set === 'object') tokens[scheme] = Object.fromEntries(Object.entries(set).filter(([n, v]) => tokenName.test(n) && typeof v === 'string' && tokenValueOk(v.trim())).map(([n, v]) => [n, v.trim()]))
  }
  const l = t.layout ?? {}
  const layout: ThemeLayout = {
    demido: oneOf(l.demido, ['dock', 'bar', 'panel'] as const),
    dock: { side: oneOf(l.dock?.side, ['left', 'right', 'bottom', 'top'] as const), size: within(l.dock?.size, 40, 96) },
    gap: within(l.gap, 0, 32),
    radius: within(l.radius, 0, 28),
    bar: { height: within(l.bar?.height, 28, 56), buttons: oneOf(l.bar?.buttons, ['left', 'right'] as const) },
    shadow: oneOf(l.shadow, ['none', 'soft', 'deep'] as const),
    arrangement: (Array.isArray(l.arrangement) ? l.arrangement : []).slice(0, 12).filter((w) => typeof w?.path === 'string' && w.path.startsWith('/')).map((w) => ({ path: w.path, snap: oneOf(w.snap, SNAPS), share: w.share && [w.share.x, w.share.y, w.share.w, w.share.h].every((n) => within(n, 0, 1) !== undefined) ? w.share : null })),
  }
  const cssOk = typeof t.css === 'string' && t.css_allowed === true && !/@import|<\/style/i.test(t.css) && (t.css.match(/url\(/gi)?.length ?? 0) === (t.css.match(/url\(\s*["']?data:/gi)?.length ?? 0)
  return { ...t, tokens, layout, css: cssOk ? t.css : null }
}

/* ───────── using one ───────── */

/** Where Demido is now: as the person chose, or as the theme says. */
export function demidoAt(t: Theme, chosen: string | undefined): DemidoAt {
  return oneOf(chosen, ['dock', 'bar', 'panel'] as const) ?? t.layout?.demido ?? 'dock'
}
/** The side the dock is on: the theme's in the dock layout. The bar and the panel layouts have theirs along the bottom. */
/** A screen as narrow as a phone's: the dock is along the bottom there whatever the theme says, as a side one would take
    a sixth of it. */
const phone = window.matchMedia('(max-width: 40rem)')
/** Too narrow for the panel beside the windows: there it comes over them, when it is asked for. */
const slim = window.matchMedia('(max-width: 64rem)')
const useMedia = (m: MediaQueryList) => useSyncExternalStore((f) => { m.addEventListener('change', f); return () => m.removeEventListener('change', f) }, () => m.matches)
export const useSlim = () => useMedia(slim)
export const isSlim = () => slim.matches
export const dockSide = (t: Theme, at: DemidoAt) => (at === 'dock' && !phone.matches ? (t.layout?.dock?.side ?? 'left') : 'bottom')
export function useLayout(): { at: DemidoAt; side: 'left' | 'right' | 'bottom' | 'top' } {
  const theme = useLook((s) => s.theme)
  const at = demidoAt(theme, useSetting<string>(LAYOUT, 'theme'))
  useMedia(phone)
  return { at, side: dockSide(theme, at) }
}

/** The theme in use, for the parts that draw by it (the dock's side, the gap). */
export const useLook = create<{ theme: Theme; installed: ThemeSummary[] }>(() => ({ theme: BUILT_IN[0], installed: [] }))

/** Its tokens as CSS, for the scheme they are for: dark when chosen, or with the system unless it is light (dark is
    Demido's default); light when chosen, or with the system when it is. A theme with values for one scheme only leaves
    the other Demido's own. The selectors weigh more than Demido's own, so a theme's value wins wherever its style is
    in the page. */
function tokenCss(t: Theme): string {
  const has = (set?: Record<string, string>) => Boolean(set && Object.keys(set).length)
  const block = (selector: string, set?: Record<string, string>) => (has(set) ? `${selector} {\n${Object.entries(set!).map(([n, v]) => `  ${n}: ${v};`).join('\n')}\n}\n` : '')
  const within = (query: string, text: string) => (text ? `@media ${query} {\n${text}}\n` : '')
  const R = ':root:root:root'
  return [
    block(R, t.tokens?.any),
    block(`${R}[data-theme="dark"]`, t.tokens?.dark),
    within('not (prefers-color-scheme: light)', block(`${R}:not([data-theme])`, t.tokens?.dark)),
    within('(prefers-color-scheme: light)', block(`${R}:not([data-theme])`, t.tokens?.light)),
    block(`${R}[data-theme="light"]`, t.tokens?.light),
  ].join('')
}

/** The documents a theme is written into: this one, and each window out of Demido while it is open. */
const docs = new Set<Document>()
function writeInto(doc: Document, t: Theme) {
  const put = (id: string, text: string) => {
    let el = doc.getElementById(id) as HTMLStyleElement | null
    if (!el) {
      el = doc.createElement('style')
      el.id = id
      doc.head.appendChild(el)
    }
    if (el.textContent !== text) el.textContent = text
  }
  put('demido-theme', tokenCss(t))
  put('demido-theme-css', t.css ?? '')
  const root = doc.documentElement
  const l = t.layout ?? {}
  const px = (name: string, n: number | null | undefined) => (n === undefined || n === null ? root.style.removeProperty(name) : root.style.setProperty(name, `${n}px`))
  px('--desk-gap', l.gap ?? 8)
  px('--desk-radius', l.radius ?? 12)
  px('--desk-bar', l.bar?.height ?? 36)
  px('--desk-dock', l.dock?.size ?? 56)
  const at = demidoAt(t, setting<string>(LAYOUT, 'theme'))
  root.dataset.layout = at
  root.dataset.dock = dockSide(t, at)
  root.dataset.buttons = l.bar?.buttons ?? 'right'
  root.dataset.shadow = l.shadow ?? 'soft'
}

/** Uses a theme now, everywhere it is drawn. */
export function applyTheme(t: Theme) {
  const theme = checked(t)
  useLook.setState({ theme })
  writeInto(document, theme)
  docs.forEach((d) => writeInto(d, theme))
  setGap(theme.layout?.gap ?? 8)
  try { localStorage.setItem(LAST, JSON.stringify(theme)) } catch { /* full or off: read again next time */ }
}
/** The theme last used, kept in this browser: the window starts in it, before the core is asked for it. */
const LAST = 'demido.look'

/** Which way what the dock opens goes (its tooltips, its popups): away from the side it is on. */
export function awayFromDock(side: NonNullable<ThemeLayout['dock']>['side']): 'right' | 'left' | 'top' | 'bottom' {
  return side === 'right' ? 'left' : side === 'bottom' ? 'top' : side === 'top' ? 'bottom' : 'right'
}

/** A window out of Demido takes the theme in use, and follows it until it closes. */
export function themeInto(doc: Document): () => void {
  docs.add(doc)
  writeInto(doc, useLook.getState().theme)
  return () => { docs.delete(doc) }
}

/** A theme by its id: one of Demido's own, or one the person added (from the core). */
export async function themeById(id: string): Promise<Theme | null> {
  const own = BUILT_IN.find((t) => t.id === id)
  if (own) return own
  try { return await coreGet<Theme>(`/themes/${encodeURIComponent(id)}`) } catch { return null }
}

/** The themes the person added, as the core lists them. */
export async function readInstalled() {
  try { useLook.setState({ installed: await coreGet<ThemeSummary[]>('/themes') }) } catch { useLook.setState({ installed: [] }) }
}

let using = ''
let placed: string | undefined
let first: Promise<void> = Promise.resolve()
/** Uses the theme the setting names, now and whenever it changes. A theme that cannot be read leaves Islands. */
export function watchLook() {
  const go = async (force = false) => {
    const id = setting<string>('appearance.look', 'islands') || 'islands'
    // The layout alone was changed: the theme is written again with it, and the windows stay as they are.
    const at = setting<string>(LAYOUT, 'theme')
    if (at !== placed) { placed = at; if (id === using) applyTheme(useLook.getState().theme) }
    if (id === using && !force) return
    using = id
    const t = (await themeById(id)) ?? BUILT_IN[0]
    // Another was chosen while this one was read: that one is used.
    if (using === id) applyTheme(t)
  }
  try {
    const last = JSON.parse(localStorage.getItem(LAST) ?? 'null') as Theme | null
    const id = setting<string>('appearance.look', 'islands') || 'islands'
    if (last?.format === 'demido-theme/1' && last.id === id && !BUILT_IN.some((t) => t.id === id)) { using = id; applyTheme(last) }
  } catch { /* nothing kept */ }
  first = go(true)
  phone.addEventListener('change', () => applyTheme(useLook.getState().theme))
  // A theme added or removed elsewhere (another window, a model asked to install one): the list is read again, and
  // the theme in use too when it was the one changed. Heard once the core is there.
  let hearing = false
  const hear = () => {
    if (hearing || !Object.keys(useSettings.getState().core).length) return
    hearing = true
    onCoreEvent('theme.added', (e) => { void readInstalled(); void readAgain(String(e.data.theme ?? '')) })
    onCoreEvent('theme.removed', () => void readInstalled())
    onMissed(() => { void readInstalled(); void readAgain(using) })
  }
  useSettings.subscribe(() => { void go(); hear() })
  hear()
  void readInstalled()
}
/** Once the theme in use has been read: a fresh desktop opens the windows it names. */
export const looked = () => first
/** The theme with this id was added again (changed): it is read again if it is the one in use. */
export async function readAgain(id: string) {
  if (id !== using) return
  const t = await themeById(id)
  if (t && using === id) applyTheme(t)
}
