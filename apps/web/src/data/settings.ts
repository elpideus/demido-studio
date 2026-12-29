/* The person's settings, for the whole window. Two kinds live side by side, and callers do not choose: `setting`,
   `useSetting` and `setSetting` look the id up and go to the right place.

   A setting the core declares is kept by the core: it checks it, logs the change and tells every open window. A few
   belong to this window alone (whether it is a desktop of windows, how a chart's candles are drawn): those are kept in
   this browser. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed, type CoreAppearance, type CoreSection, type CoreSetting, type CoreSettings } from './core'
import { toast } from './toasts'

const SETTINGS_KEY = 'demido-settings'
/** Where they were kept until the end of 2026: what is there is brought over, once. */
const OLD_SETTINGS_KEY = 'demido-preview-settings'
/** What the core's settings were on the last visit, so the theme is right before the core has answered. Read by
    public/appearance.js too, before the first paint. */
const CORE_SETTINGS_KEY = 'demido-core-settings'
const SYSTEM_ACCENT_KEY = 'demido-core-system-accent'

interface Settings {
  /** Those of this window alone, by id. Kept in this browser. */
  own: Record<string, unknown>
  /** Those the core declares, by id, with their values. Empty until the core has answered. */
  core: Record<string, CoreSetting>
  sections: CoreSection[]
  /** The system's accent as the core reads it. `null` until the core has answered. `here` is false when this window is
      on another computer than the core: its desktop is not ours. */
  systemAccent: (CoreAppearance & { here: boolean }) | null
}

function loadStored(key: string): Record<string, unknown> {
  try {
    return JSON.parse(localStorage.getItem(key) || '{}')
  } catch {
    return {}
  }
}
/** This window's own settings; from their old place the first time, which is then empty. */
function loadOwn(): Record<string, unknown> {
  try {
    const old = localStorage.getItem(OLD_SETTINGS_KEY)
    if (old !== null) {
      // The old goes first: a browser whose storage is full has no room for both.
      localStorage.removeItem(OLD_SETTINGS_KEY)
      if (localStorage.getItem(SETTINGS_KEY) === null) localStorage.setItem(SETTINGS_KEY, old)
    }
  } catch {}
  return loadStored(SETTINGS_KEY)
}
/** The core's values as last seen. Used only until the core answers. */
let remembered: Record<string, unknown> = loadStored(CORE_SETTINGS_KEY)
/** The system accent as last read through the core, for the same reason. */
let rememberedAccent: string | null = (() => {
  try {
    return localStorage.getItem(SYSTEM_ACCENT_KEY)
  } catch {
    return null
  }
})()

export const useSettings = create<Settings>(() => ({ own: loadOwn(), core: {}, sections: [], systemAccent: null }))

const get = useSettings.getState
const set = useSettings.setState

function pick<T>(state: Settings, key: string, fallback: T): T {
  const kept = state.core[key]
  if (kept) return kept.value as T
  const v = key in remembered ? remembered[key] : state.own[key]
  return (v === undefined ? fallback : v) as T
}
export function setting<T>(key: string, fallback: T): T {
  return pick(get(), key, fallback)
}
export function useSetting<T>(key: string, fallback: T): T {
  return useSettings((s) => pick(s, key, fallback))
}
/** Changes a setting. `undefined` puts it back to its default. */
export function setSetting(key: string, value: unknown) {
  if (get().core[key]) {
    changeInCore(key, value)
    return
  }
  const own = { ...get().own }
  if (value === undefined) delete own[key]
  else own[key] = value
  set({ own })
  try {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(own))
  } catch {}
  applyAppearance()
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b)

function keep(entry: CoreSetting) {
  const core = { ...get().core, [entry.def.id]: entry }
  set({ core })
  remembered = Object.fromEntries(Object.values(core).map((e) => [e.def.id, e.value]))
  try {
    localStorage.setItem(CORE_SETTINGS_KEY, JSON.stringify(remembered))
  } catch {}
  applyAppearance()
}

/* A slider or a colour well changes many times a second. The screen follows at once; the core is told the
   last value once the hand rests. While a change is on its way, the core's own news about that setting is
   not applied: it would be older than what is on screen. */
const SETTLE_MS = 200
const writes = new Map<string, { timer: ReturnType<typeof setTimeout> | null; busy: boolean; next: { value: unknown } | null }>()

function changeInCore(key: string, value: unknown) {
  const now = get().core[key]
  const shown = value === undefined ? now.def.default : value
  keep({ def: now.def, value: shown, changed: !same(shown, now.def.default) })
  const w = writes.get(key) ?? { timer: null, busy: false, next: null }
  writes.set(key, w)
  w.next = { value }
  if (w.busy) return
  if (w.timer) clearTimeout(w.timer)
  w.timer = setTimeout(() => void send(key), SETTLE_MS)
}

async function send(key: string) {
  const w = writes.get(key)
  if (!w?.next) return
  const { value } = w.next
  w.next = null
  w.timer = null
  w.busy = true
  try {
    const path = `/settings/${encodeURIComponent(key)}`
    const kept = value === undefined ? await coreSend<CoreSetting>('DELETE', path) : await coreSend<CoreSetting>('PUT', path, { value })
    if (!w.next) keep(kept)
  } catch (e) {
    // The core refused, in its own words. Show them, and show what the core really holds.
    w.next = null
    toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed')
    try {
      keep(await coreGet<CoreSetting>(`/settings/${encodeURIComponent(key)}`))
    } catch {}
  }
  w.busy = false
  if (w.next) void send(key)
  else writes.delete(key)
}

/** Every setting the core declares, as it is now. One being changed here is left alone: what is on screen is newer. */
async function readSettings() {
  try {
    const all = await coreGet<CoreSettings>('/settings')
    set({ sections: all.sections })
    all.settings.filter((s) => !writes.has(s.def.id)).forEach(keep)
  } catch (e) {
    toast(`The core did not give its settings. ${(e as Error).message}`, undefined, 'task-failed')
  }
}

/** Reads what the core keeps, and follows it from then on. */
export async function followSettings() {
  await readSettings()
  onMissed(() => void readSettings())
  onCoreEvent('setting.changed', (e) => {
    const now = e.subject ? get().core[e.subject] : undefined
    if (!now || writes.has(now.def.id)) return
    keep({ def: now.def, value: e.data.to, changed: !same(e.data.to, now.def.default) })
  })
  void readSystemAccent()
  // The accent is changed in the system's own settings, which means leaving this window. Ask again on return.
  document.addEventListener('visibilitychange', () => { if (!document.hidden) void readSystemAccent() })
  window.addEventListener('focus', () => void readSystemAccent())
}

/** This browser is not let in: nothing remembered of the core's settings applies. */
export function forgetSettings() {
  if (!Object.keys(remembered).length) return
  remembered = {}
  rememberedAccent = null
  try {
    localStorage.removeItem(CORE_SETTINGS_KEY)
    localStorage.removeItem(SYSTEM_ACCENT_KEY)
  } catch {}
  applyAppearance()
}

/** "Automatic" follows the system's accent. The core can read it, but only its own computer's.
    Getting the focus back fires two signals at once; one reading serves both. */
let readingAccent: Promise<void> | null = null
function readSystemAccent(): Promise<void> {
  readingAccent ??= readSystemAccentNow().finally(() => { readingAccent = null })
  return readingAccent
}
async function readSystemAccentNow() {
  const here = ['127.0.0.1', 'localhost', '[::1]', '::1'].includes(location.hostname)
  let seen: CoreAppearance = { accent: null, source: null, supported: false }
  if (here) {
    try {
      seen = await coreGet<CoreAppearance>('/system/appearance')
    } catch {
      return // keep what was known; the next look may work
    }
  }
  const before = get().systemAccent
  if (before && before.accent === seen.accent && before.supported === seen.supported && before.here === here) return
  set({ systemAccent: { ...seen, here } })
  rememberedAccent = seen.accent
  try {
    if (seen.accent) localStorage.setItem(SYSTEM_ACCENT_KEY, seen.accent)
    else localStorage.removeItem(SYSTEM_ACCENT_KEY)
  } catch {}
  applyAppearance()
}

/** Theme, text size and accent are applied to <html>, where the brand tokens read them. */
export function applyAppearance() {
  const el = document.documentElement
  // A theme swap is one change: every part at once, none fading at its own speed.
  el.setAttribute('data-swapping', '')
  requestAnimationFrame(() => requestAnimationFrame(() => el.removeAttribute('data-swapping')))
  const theme = setting<string>('appearance.theme', 'system')
  if (theme === 'dark' || theme === 'light') el.dataset.theme = theme
  else delete el.dataset.theme
  const size = setting('appearance.textSize', 100)
  el.style.fontSize = size === 100 ? '' : `${size}%`
  const mode = setting<string>('appearance.accent', 'auto')
  const read = get().systemAccent
  const system = (read ? read.accent : rememberedAccent) ?? ''
  const accent = mode === 'custom' ? setting('appearance.accentCustom', '#68efaf') : mode === 'auto' ? system : ''
  if (accent) el.style.setProperty('--d-color-accent-source', accent)
  else el.style.removeProperty('--d-color-accent-source')
}
