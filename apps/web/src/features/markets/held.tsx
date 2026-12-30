/* What can be done with a chosen drawing, over the chart: its colour, how thick, dashed, its words, an alert on it. */
import { Bell, Copy, Lock, LockOpen, Minus, Pencil, Trash2 } from 'lucide-react'
import { Button, Icon, Menu, Tip } from '@/ui'
import { INKS, nameOfShape, type Drawing, type Extras } from './shapes'

const Dot = ({ colour }: { colour: string }) => <span className="mk__dot" style={{ background: colour }} />

export function HeldBar({ d, onChange, onWords, onAlert, onCopy, onRemove }: { d: Drawing; onChange: (to: Extras) => void; onWords?: () => void; onAlert?: () => void; onCopy: () => void; onRemove: () => void }) {
  const { colour = INKS[0]!.value, width = 1.5, dash = false } = d.style ?? {}
  const looks = (to: NonNullable<Extras['style']>) => onChange({ style: { ...d.style, ...to } })
  const act = (label: string, icon: typeof Bell, run: () => void) => <Tip label={label}><Button size="sm" variant="ghost" iconOnly aria-label={label} onClick={run}><Icon icon={icon} size="sm" /></Button></Tip>
  const plan = d.type === 'long' || d.type === 'short'
  return (
    <div className="mk__held" role="toolbar" aria-label={`${nameOfShape(d.type)}: what to do with it`}>
      {!plan && <Menu items={[{ kind: 'label', label: 'Colour' }, ...INKS.map((i) => ({ label: i.label, lead: <Dot colour={i.value} />, checked: i.value === colour, onSelect: () => looks({ colour: i.value }) }))]} trigger={<Button size="sm" variant="ghost" iconOnly aria-label="Colour"><Dot colour={colour} /></Button>} />}
      {!plan && d.type !== 'text' && <Menu items={[{ kind: 'label', label: 'Line' }, ...([[1, 'Thin'], [1.5, 'Plain'], [2.5, 'Thick'], [4, 'Very thick']] as const).map(([w, label]) => ({ label, checked: w === width, onSelect: () => looks({ width: w }) })), { kind: 'sep' as const }, { label: 'Dashed', checked: dash, onSelect: () => looks({ dash: !dash }) }]} trigger={<Button size="sm" variant="ghost" iconOnly aria-label="How the line is drawn"><Icon icon={Minus} size="sm" /></Button>} />}
      {d.type === 'text' && onWords && act('Change the words…', Pencil, onWords)}
      {onAlert && act('Alert when the price crosses it…', Bell, onAlert)}
      {act('Duplicate', Copy, onCopy)}
      {act(d.locked ? 'Unlock' : 'Lock, so that it stays where it is', d.locked ? LockOpen : Lock, () => onChange({ locked: !d.locked }))}
      {act('Remove', Trash2, onRemove)}
    </div>
  )
}
