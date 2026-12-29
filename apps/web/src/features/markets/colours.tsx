/* The candles' two colours, and those of what is laid over them. */
import type { CSSProperties } from 'react'
import { setSetting, useSetting } from '@/data/settings'

type CandleStyle = 'classic' | 'hollow' | 'custom'
export const CANDLE_OPTIONS: { value: CandleStyle; label: string }[] = [
  { value: 'classic', label: 'Green and red' },
  { value: 'hollow', label: 'Hollow and solid' },
  { value: 'custom', label: 'Custom' },
]
/** Apart from the built-ins' own colours (orange, blue, teal and gray), so a compared line is never taken for one. */
export const COMPARE_COLOURS = ['var(--mk-purple)', 'var(--mk-pink)', 'var(--mk-lime)', 'var(--mk-brown)', 'var(--d-color-text-secondary)']

/** The two candle colours, as CSS variables for the chart and the watchlist. */
export function useCandleColours() {
  const style = useSetting<CandleStyle>('markets.candles', 'classic')
  const up = useSetting('markets.up', '#26a69a')
  const down = useSetting('markets.down', '#ef5350')
  const vars =
    style === 'classic'
      ? { '--mk-up': 'var(--d-color-success-base)', '--mk-down': 'var(--d-color-danger-base)' }
      : style === 'custom'
        ? { '--mk-up': up, '--mk-down': down }
        : { '--mk-up': 'var(--d-color-text-primary)', '--mk-down': 'var(--d-color-text-secondary)' }
  return { style, up, down, vars: vars as CSSProperties }
}

/** The person's own two colours, when they chose them over the ready-made ones. */
export function CandleColours() {
  const { style, up, down } = useCandleColours()
  if (style !== 'custom') return <span className="d-type-caption d-text-tertiary">Set “Candle colours” to Custom first.</span>
  return (
    <span className="app-row">
      <input className="d-colorwell" type="color" aria-label="Colour of rising candles" value={up} onChange={(e) => setSetting('markets.up', e.target.value)} />
      <input className="d-colorwell" type="color" aria-label="Colour of falling candles" value={down} onChange={(e) => setSetting('markets.down', e.target.value)} />
    </span>
  )
}
