/* The wallpaper (DECISIONS I12, I13; research note 48): what is behind the desktop's windows, from the core. Demido's
   own are data drawn here as CSS gradients (shapes of colour, with a fine grain so that no gradient bands), each with a
   dark and a light form; the system's and the person's pictures are served by the core. Every way of drawing one gives
   a dark and a light value, and CSS picks between them as the theme's tokens are picked (`desktop.css`, `.wp`). */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { setSetting } from './settings'
import { toast } from './toasts'

export interface Blob { at: [number, number]; size: number; colour: string; strength: number }
export interface Mesh { base: string; blobs: Blob[] }
export interface Preset { id: string; name: string; dark: Mesh; light: Mesh }
export interface Gradient { id: string; name: string; angle: number; stops: string[] }
export interface Colour { id: string; name: string; hex: string }
export interface Picture { id: string; name: string; from: string; size: number; kind: string; added_at: number }
export interface SystemWallpaper {
  supported: boolean; found: boolean; source: string | null; colour: string | null; kind: string | null
  shown_by_browsers: boolean; has_dark: boolean; version: string | null; why: string | null
}
export interface Wallpapers { presets: Preset[]; gradients: Gradient[]; colours: Colour[]; pictures: Picture[]; system: SystemWallpaper }

export const SETTING = 'appearance.wallpaper'

export const useWallpapers = create<{ all: Wallpapers | null; failed: boolean }>(() => ({ all: null, failed: false }))

export async function readWallpapers() {
  try { useWallpapers.setState({ all: await coreGet<Wallpapers>('/wallpaper'), failed: false }) } catch { useWallpapers.setState({ failed: true }) }
}

let heard = false
/** Reads them once, and again when the pictures change, and the system's while it may have changed: every minute and
    when the window comes back into view (a desktop says nothing when its wallpaper changes). */
export function watchWallpapers() {
  if (heard) return
  heard = true
  void readWallpapers()
  onCoreEvent('wallpaper.pictures', () => void readWallpapers())
  onMissed(() => void readWallpapers())
  const again = () => { if (document.visibilityState === 'visible') void readWallpapers() }
  document.addEventListener('visibilitychange', again)
  window.addEventListener('focus', again)
  setInterval(again, 60_000)
}

let heeded = false
/** A model changed the wallpaper (`set_wallpaper`): the person is told, with Undo. Once, for every window. */
export function heedModels() {
  if (heeded) return
  heeded = true
  onCoreEvent('wallpaper.changed_by_model', (e) => {
    const from = typeof e.data.from === 'string' ? e.data.from : 'theme'
    toast(`A model changed the wallpaper to ${String(e.data.said ?? 'another')}.`, { label: 'Undo', run: () => setSetting(SETTING, from) }, 'task-done')
  })
}

export const addPicture = async (file: File) => {
  const res = await fetch(`/api/v1/wallpaper/pictures?name=${encodeURIComponent(file.name)}`, { method: 'POST', headers: { 'content-type': 'application/octet-stream' }, body: file })
  if (!res.ok) throw new Error(((await res.json().catch(() => null)) as { message?: string } | null)?.message ?? `The core answered ${res.status}.`)
  return (await res.json()) as Picture
}
export const pictureFromPlace = (place: string, path: string) => coreSend<Picture>('POST', '/wallpaper/pictures/from-place', { place, path })
export const removePicture = (id: string) => coreSend<Picture>('DELETE', `/wallpaper/pictures/${encodeURIComponent(id)}`)

/* ───────── drawing one ───────── */


const rgba = (hex: string, a: number) => {
  const n = parseInt(hex.slice(1), 16)
  return `rgb(${(n >> 16) & 255} ${(n >> 8) & 255} ${n & 255} / ${Math.max(0, Math.min(1, a)).toFixed(3)})`
}

/** One of Demido's own in one mode: each shape a circle that fades out as light does, over the ground colour. The
    sizes are of the wallpaper's own longer side (`cqmax`), so a small picture of it in Settings looks as the desktop. */
export function meshCss(m: Mesh): string {
  const shapes = m.blobs.map((b) => {
    const c = (k: number) => rgba(b.colour, b.strength * k)
    return `radial-gradient(circle ${b.size}cqmax at ${b.at[0]}% ${b.at[1]}%, ${c(1)} 0%, ${c(0.62)} 30%, ${c(0.25)} 60%, ${c(0)} 100%)`
  })
  return `${shapes.join(', ')}, ${m.base}`
}

export interface Drawn {
  /** The `background` for a dark desktop and for a light one. */
  dark: string
  light: string
  /** Whether a grain goes over it. */
  grain: boolean
  /** What it is, in words, for Settings and the window's own label. */
  said: string
  /** Why it could not be drawn as asked, when it could not (the system's is a kind of picture browsers do not draw). */
  problem?: string
}

const GROUND: Drawn = { dark: 'var(--d-color-bg-sunken)', light: 'var(--d-color-bg-sunken)', grain: false, said: "Demido's ground" }

const fitOf = (fit: string) => {
  switch (fit) {
    case 'fit': return 'center / contain no-repeat'
    case 'center': return 'center / auto no-repeat'
    case 'tile': return 'top left / auto repeat'
    default: return 'center / cover no-repeat'
  }
}

/** How a wallpaper, as the setting writes it, is drawn. `theme`: the wallpaper the theme in use names, if any. */
export function drawn(value: string, all: Wallpapers | null, fit: string, theme?: string | null): Drawn {
  if (value === 'theme') return theme && theme !== 'theme' ? drawn(theme, all, fit, null) : GROUND
  const [kind, ...rest] = value.split(':')
  const what = rest.join(':')
  const behind = 'var(--d-color-bg-sunken)'
  switch (kind) {
    case 'preset': {
      const p = all?.presets.find((x) => x.id === what)
      return p ? { dark: meshCss(p.dark), light: meshCss(p.light), grain: true, said: p.name } : GROUND
    }
    case 'gradient': {
      const g = all?.gradients.find((x) => x.id === what)
      const [angle, ...stops] = g ? [String(g.angle), ...g.stops] : what.split(',')
      if (stops.length < 2) return GROUND
      const css = `linear-gradient(${parseInt(angle, 10) || 0}deg, ${stops.join(', ')})`
      return { dark: css, light: css, grain: true, said: g ? g.name : 'A gradient of your own' }
    }
    case 'color':
      return /^#[0-9a-f]{6}$/i.test(what) ? { dark: what, light: what, grain: false, said: all?.colours.find((c) => c.hex === what.toLowerCase())?.name ?? what } : GROUND
    case 'picture': {
      const p = all?.pictures.find((x) => x.id === what)
      if (all && !p) return { ...GROUND, problem: 'That picture is gone.' }
      const css = `url("/api/v1/wallpaper/pictures/${encodeURIComponent(what)}") ${fitOf(fit)}, ${behind}`
      return { dark: css, light: css, grain: false, said: p?.name ?? 'A picture of yours' }
    }
    case 'system': {
      const s = all?.system
      if (!s) return GROUND
      if (!s.found) return { ...GROUND, problem: s.why ?? "The system's wallpaper could not be read." }
      if (s.colour) return { dark: s.colour, light: s.colour, grain: false, said: "The system's colour" }
      if (!s.shown_by_browsers) return { ...GROUND, problem: s.why ?? 'Browsers do not draw that picture.' }
      const at = (dark: boolean) => `url("/api/v1/wallpaper/system/picture?v=${s.version ?? ''}${dark ? '&dark=true' : ''}") ${fitOf(fit)}, ${behind}`
      return { dark: at(s.has_dark), light: at(false), grain: false, said: "The system's wallpaper" }
    }
    default:
      return GROUND
  }
}

/** The style that hands a drawn wallpaper to CSS, which picks the dark or the light one (`.wp`). */
export const wallpaperStyle = (d: Drawn) => ({ '--wp-dark': d.dark, '--wp-light': d.light } as Record<string, string>)
