/* Looking back as if it were then (M40): the chart ends at a candle of the past, and goes on from there one candle at a
   time, by hand or by itself. Indicators show what they showed then: none of them looks ahead. Nothing is bought or sold. */
import { useEffect, useRef, useState } from 'react'
import { ChevronDown, Pause, Play, SkipForward, StepBack, StepForward } from 'lucide-react'
import { Button, Icon, Menu, Tip } from '@/ui'
import { candleTime } from '@/ui/format'
import type { Candle } from './kept'
import type { Market } from './market'
import { placeFrom } from './series'

const SPEEDS: { ms: number; label: string }[] = [{ ms: 2000, label: 'One every 2 seconds' }, { ms: 1000, label: 'One a second' }, { ms: 400, label: '2.5 a second' }, { ms: 120, label: '8 a second' }]

export function useReplay() {
  /** The last moment that is shown; `null` for all there is. */
  const [at, setAt] = useState<number | null>(null)
  const [playing, setPlaying] = useState(false)
  const [speed, setSpeed] = useState(1000)
  const now = useRef<{ all: Candle[]; interval: number }>({ all: [], interval: 0 })
  const step = (by: 1 | -1) => setAt((was) => {
    const { all } = now.current
    if (was === null || !all.length) return was
    // The candle after the last one shown, or the one before it.
    const to = Math.max(0, placeFrom(all, was + 1) - 1 + by)
    if (to >= all.length - 1) { setPlaying(false); return all[all.length - 1]!.t }
    return all[to]!.t
  })
  useEffect(() => {
    if (!playing || at === null) return
    const every = setInterval(() => step(1), speed)
    return () => clearInterval(every)
  }, [playing, speed, at === null])
  return {
    at, playing, speed, setSpeed, setPlaying, step,
    /** What there is to go through. */
    along: (all: Candle[], interval: number) => { now.current = { all, interval } },
    start: (time: number) => { setAt(time); setPlaying(false) },
    end: () => { setAt(null); setPlaying(false) },
  }
}

export function ReplayBar({ m }: { m: Market }) {
  const { at, playing, speed, setSpeed, setPlaying, step, end } = m.replay
  if (at === null) return null
  const last = m.series.all[m.series.all.length - 1], over = !last || at >= last.t
  return (
    <div className="mkr__replay" role="toolbar" aria-label="Looking back">
      <span className="mkr__replay-at">As it was on {candleTime(m.last?.t ?? at, m.interval)}</span>
      <Tip label="One candle back"><Button size="sm" variant="ghost" iconOnly aria-label="One candle back" onClick={() => step(-1)}><Icon icon={StepBack} size="sm" /></Button></Tip>
      <Tip label={playing ? 'Pause' : 'Go on by itself'}><Button size="sm" variant="ghost" iconOnly aria-label={playing ? 'Pause' : 'Go on by itself'} disabled={over} onClick={() => setPlaying(!playing)}><Icon icon={playing ? Pause : Play} size="sm" /></Button></Tip>
      <Tip label="One candle on"><Button size="sm" variant="ghost" iconOnly aria-label="One candle on" disabled={over} onClick={() => step(1)}><Icon icon={StepForward} size="sm" /></Button></Tip>
      <Menu side="top" items={[{ kind: 'label', label: 'How fast it goes on' }, ...SPEEDS.map((s) => ({ label: s.label, checked: s.ms === speed, onSelect: () => setSpeed(s.ms) }))]} trigger={<Button size="sm" variant="ghost" aria-label="How fast it goes on">{SPEEDS.find((s) => s.ms === speed)!.label}<Icon icon={ChevronDown} size="sm" /></Button>} />
      <Button size="sm" variant="ghost" onClick={end}><Icon icon={SkipForward} size="sm" />Back to now</Button>
    </div>
  )
}
