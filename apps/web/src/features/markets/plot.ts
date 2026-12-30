/* What the chart draws: candles, and what an indicator puts on them. */
export interface Candle { o: number; h: number; l: number; c: number; v: number }
/** A candle has no value where an indicator needs more history than there is before it. */
type Num = number | null
/** How long one candle lasts, and how that is said. */
export interface Timeframe { label: string; minutes: number }

export interface Line { values: Num[]; color: string; dash?: boolean; /** Steps from one candle to the next, filled down to nothing, or a dot for each. */ style?: 'line' | 'step' | 'area' | 'dots'; width?: number; colorAt?: (i: number) => string }
export interface Plot {
  lines?: Line[]
  /** A filled area between two lines. */
  band?: { upper: Num[]; lower: Num[]; color: string; colorAt?: (i: number) => string }
  /** Columns from zero. */
  bars?: { values: Num[]; colorAt: (i: number) => string }[]
  guides?: number[]
  range?: [number, number]
  /** The value shown in the legend for candle i. */
  read: (i: number) => string
}
export interface Drawer { where: 'price' | 'pane'; plot: (c: Candle[]) => Plot }

/** Heikin Ashi: averaged candles that smooth a trend. */
export function heikin(c: Candle[]): Candle[] {
  const out: Candle[] = []
  c.forEach((x, i) => {
    const close = (x.o + x.h + x.l + x.c) / 4
    const open = i === 0 ? (x.o + x.c) / 2 : (out[i - 1].o + out[i - 1].c) / 2
    out.push({ o: open, c: close, h: Math.max(x.h, open, close), l: Math.min(x.l, open, close), v: x.v })
  })
  return out
}
