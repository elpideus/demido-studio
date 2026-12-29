/* The tone of words that stand on the wallpaper itself, with no card under them: the home screen's date (DECISIONS I28). */
import { useEffect, useState } from 'react'
import { useSetting } from '@/data/settings'
import { drawn, SETTING, useWallpapers } from '@/data/wallpaper'
import { useLook } from './themes'

/** Whether light is the scheme in use: chosen, or the system's. */
export function useLight(): boolean {
  const chosen = useSetting<string>('appearance.theme', 'system')
  const [system, setSystem] = useState(() => matchMedia('(prefers-color-scheme: light)').matches)
  useEffect(() => {
    const q = matchMedia('(prefers-color-scheme: light)')
    const on = () => setSystem(q.matches)
    q.addEventListener('change', on)
    return () => q.removeEventListener('change', on)
  }, [])
  return chosen === 'light' || (chosen === 'system' && system)
}

/** How bright a colour is to the eye, 0 to 1 (the contrast rules' relative luminance). */
export function luminance(r: number, g: number, b: number): number {
  const part = (v: number) => { const c = v / 255; return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4 }
  return 0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
}
const ofHex = (hex: string) => { const n = parseInt(hex.slice(1), 16); return luminance((n >> 16) & 255, (n >> 8) & 255, n & 255) }

/** The brightness of a picture where the words are: a strip across its middle, a little above the centre. */
function ofPicture(url: string): Promise<number | null> {
  return new Promise((done) => {
    const img = new Image()
    img.onload = () => {
      try {
        const at = document.createElement('canvas')
        at.width = 40; at.height = 24
        const c = at.getContext('2d', { willReadFrequently: true })!
        c.drawImage(img, 0, 0, 40, 24)
        const d = c.getImageData(12, 7, 16, 6).data
        let sum = 0
        for (let i = 0; i < d.length; i += 4) sum += luminance(d[i], d[i + 1], d[i + 2])
        done(sum / (d.length / 4))
      } catch { done(null) }
    }
    img.onerror = () => done(null)
    img.src = url
  })
}

/** The tone of words that stand on the wallpaper itself: `light` or `dark`, whichever reads better there; null on
    Demido's own ground, where the theme's text colour is right. */
export function useToneOnWallpaper(): 'light' | 'dark' | null {
  const value = useSetting<string>(SETTING, 'theme')
  const dim = useSetting<number>('appearance.wallpaperDim', 0)
  const all = useWallpapers((s) => s.all)
  const themes = useLook((s) => s.theme.wallpaper)
  const dark = !useLight()
  const [tone, setTone] = useState<'light' | 'dark' | null>(null)
  const paint = drawn(value, all, 'fill', themes)[dark ? 'dark' : 'light']
  useEffect(() => {
    let gone = false
    const url = /^url\("([^"]+)"\)/.exec(paint)?.[1]
    const hexes = paint.match(/#[0-9a-f]{6}/gi) ?? []
    void (url ? ofPicture(url) : Promise.resolve(hexes.length ? hexes.reduce((n, h) => n + ofHex(h), 0) / hexes.length : null)).then((l) => {
      if (gone) return
      // The veil over it brings it nearer to the ground of the theme.
      const seen = l === null ? null : l * (1 - dim / 100) + (dark ? 0.005 : 0.85) * (dim / 100)
      setTone(seen === null ? null : seen > 0.18 ? 'dark' : 'light')
    })
    return () => { gone = true }
  }, [paint, dim, dark])
  return tone
}
