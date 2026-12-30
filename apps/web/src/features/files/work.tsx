/* What is under way with files, at the foot of the window: which thing it is at, how far it is, how long it will take, and a way
   to stop it. Only what takes longer than a moment is shown. */
import { useEffect, useState } from 'react'
import { ArrowUpFromLine, Copy, FolderInput, PackageOpen, PackagePlus, Trash2, Undo2, X, type LucideIcon } from 'lucide-react'
import { stopWork, useWork, watchWork, type Work } from '@/data/files'
import { Button, Icon, Tip } from '@/ui'
import { count, length, plural, shortSize } from '@/ui/format'
import { seen } from './kinds'

const SAYS: Record<string, [words: string, sign: LucideIcon]> = {
  copy: ['Copying', Copy], move: ['Moving', FolderInput], delete: ['Deleting', Trash2], upload: ['Uploading', ArrowUpFromLine], pack: ['Packing', PackagePlus], unpack: ['Unpacking', PackageOpen], undo: ['Undoing', Undo2],
}
/** Shorter than this, it is over before anyone read it. */
const A_MOMENT = 600
const SHOWN = 3

/** How long it still takes at the pace it had so far; nothing while that would be a guess. */
export function leftOf(w: Pick<Work, 'done' | 'all' | 'things_done' | 'things' | 'since'>, now: number): string {
  const part = w.all ? w.done / w.all : w.things > 1 ? w.things_done / w.things : 0, gone = now - w.since
  if (gone < 3000 || part < 0.01 || part >= 1) return ''
  const left = (gone / part - gone) / 1000
  return left < 5 ? 'a few seconds left' : left < 60 ? 'less than a minute left' : `about ${length(Math.ceil(left / 60) * 60)} left`
}

export function WorkStrip() {
  const list = useWork((s) => s.list)
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => { watchWork() }, [])
  // What a folder comes to is told where it was asked for.
  const under = list.filter((w) => SAYS[w.what])
  const some = under.length > 0
  useEffect(() => {
    if (!some) return
    setNow(Date.now())
    const t = window.setInterval(() => setNow(Date.now()), 400)
    return () => window.clearInterval(t)
  }, [some])
  const shown = under.filter((w) => now - w.since > A_MOMENT)
  if (!shown.length) return null
  return (
    <section className="files__work" aria-label="Under way">
      {shown.slice(0, SHOWN).map((w) => {
        const [words, sign] = SAYS[w.what]!, part = w.all ? w.done / w.all : w.things ? w.things_done / w.things : 0
        const said = [w.all ? `${shortSize(w.done)} of ${shortSize(w.all)}` : w.done ? shortSize(w.done) : '', w.things > 1 ? `${count(Math.min(w.things, w.things_done + 1))} of ${count(w.things)}` : '', leftOf(w, now)].filter(Boolean)
        return (
          <div key={w.id} className="files__work-line">
            <Icon icon={sign} size="sm" />
            <span className="files__work-name"><span>{words} </span><span className="files__name" dir="auto" title={seen(w.name)}>{seen(w.name)}</span></span>
            <span className="files__work-said">{said.join(' · ')}</span>
            <Tip label="Stop it"><Button variant="ghost" size="sm" iconOnly aria-label={`Stop: ${words.toLowerCase()} ${seen(w.name)}`} onClick={() => stopWork(w.id)}><Icon icon={X} size="sm" /></Button></Tip>
            <progress className="files__work-bar" value={part ? Math.min(1, part) : undefined} max={1} aria-label={`${words} ${seen(w.name)}`} />
          </div>
        )
      })}
      {shown.length > SHOWN && <p className="files__work-more">And {plural(shown.length - SHOWN, 'other thing')} under way.</p>}
    </section>
  )
}
