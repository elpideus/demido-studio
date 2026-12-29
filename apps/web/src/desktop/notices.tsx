/* The bell (DECISIONS I48): the notices that went by, the newest first, what each was, when, and a press to the very thing.
   In sight in every layout and in the classic view. */
import { useContext, useEffect, useRef, useState } from 'react'
import { Popover } from '@base-ui/react/popover'
import { Bell as BellIcon, BellOff, BellRing, Clock, Settings2, Trash2, X } from 'lucide-react'
import { changeNotices, goTo, kindOf, untilMorning, useNotices, type Notice } from '@/data/notices'
import { desktopNotices, setDesktopNotices } from '@/data/schedules'
import { Button, Glyph, Icon, Menu, RailSide, Tip, type MenuEntry } from '@/ui'
import { clock, dayOf, moment, shortTime } from '@/ui/format'
import { List, Row } from '@/ui/list'
import './notices.css'

const NONE: Notice[] = []
const endOf = (until: number) => (dayOf(until) === 'Today' ? clock(until) : moment(until, true))

export function Bell({ className = 'dock__item', name }: { className?: string; /** Said under it, in the classic view's rail. */ name?: string }) {
  const side = useContext(RailSide)
  const now = useNotices((s) => s.now)
  const [open, setOpen] = useState(false)
  // Those not seen when the list was opened stay marked until it is closed.
  const [seen, setSeen] = useState(0)
  const list = now?.notices ?? NONE
  const fresh = now ? list.filter((n) => n.seq > now.seen).length : 0
  const quiet = Boolean(now && now.quiet_until > Date.now())
  const newest = list[0]?.seq ?? 0
  const turn = (on: boolean) => { if (on) setSeen(now?.seen ?? 0); setOpen(on) }
  // What comes while the list is open is seen as it comes.
  useEffect(() => { if (open && fresh) void changeNotices({ seen: newest }) }, [open, fresh, newest])
  const said = ['Notices', fresh > 0 && `${fresh} new`, quiet && 'silent'].filter(Boolean).join(', ')
  return (
    <Popover.Root open={open} onOpenChange={turn}>
      <Tip side={side} label={said}>
        <Popover.Trigger className={`${className} bell`} aria-label={said}>
          <Icon icon={quiet ? BellOff : BellIcon} size="lg" />
          {name && <span>{name}</span>}
          {fresh > 0 && <i className="bell__dot" aria-hidden="true" />}
        </Popover.Trigger>
      </Tip>
      <Popover.Portal>
        <Popover.Positioner side={side} align="end" sideOffset={10} className="app-layer">
          <Shown list={list} seen={seen} newest={newest} quietUntil={quiet ? now!.quiet_until : 0} onGone={() => setOpen(false)} />
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  )
}

function Shown({ list, seen, newest, quietUntil, onGone }: { list: Notice[]; seen: number; newest: number; quietUntil: number; onGone: () => void }) {
  const problem = useNotices((s) => s.problem)
  const [outside, setOutside] = useState(desktopNotices)
  const box = useRef<HTMLDivElement>(null)
  // The row that had the keyboard may be gone: it stays in the list, not at the start of the page.
  useEffect(() => { const el = box.current; if (el && el.ownerDocument.activeElement === el.ownerDocument.body) el.focus() }, [list.length])
  const silence = (minutes: number) => () => void changeNotices({ quiet_minutes: minutes })
  const menu: MenuEntry[] = [
    quietUntil
      ? { label: 'Show them again as they come', lead: <Icon icon={BellRing} size="sm" />, onSelect: silence(0) }
      : { kind: 'more', label: 'Silence', lead: <Icon icon={BellOff} size="sm" />, items: [
        { label: 'For an hour', onSelect: silence(60) }, { label: 'Until the morning', hint: '8:00', onSelect: () => silence(untilMorning())() }, { label: 'For a week', onSelect: silence(7 * 24 * 60) },
      ] },
    ...(outside === 'on' || outside === 'off' ? [{ label: 'Also while Demido is behind other windows', checked: outside === 'on', stays: true, onSelect: () => void setDesktopNotices(outside === 'off').then(setOutside) }] : []),
    { kind: 'sep' },
    { label: 'Clear the list', lead: <Icon icon={Trash2} size="sm" />, disabled: !list.length, onSelect: () => void changeNotices({ clear: newest }) },
  ]
  const show = (n: Notice) => { goTo(n.path); onGone() }
  return (
    <Popover.Popup className="d-menu app-pop notices" ref={box} tabIndex={-1}>
      <header className="notices__head">
        <Popover.Title className="d-type-headline">Notices</Popover.Title>
        <Menu align="end" items={menu} trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for the notices"><Icon icon={Settings2} size="sm" /></Button>} />
      </header>
      {quietUntil > 0 && <p className="notices__quiet"><Icon icon={Clock} size="sm" /><span>Silent until {endOf(quietUntil)}. New ones are only listed here.</span><Button size="sm" onClick={silence(0)}>End it</Button></p>}
      {problem ? <p className="notices__none">The notices could not be read. {problem}</p> : !list.length ? <p className="notices__none">Nothing here. Questions and plans of models, what your schedules gave, price alerts and missed calls are listed, the last one first.</p> : (
        <List label="The last one first" className="notices__list">
          {list.map((n) => {
            const { glyph, icon, tone, open } = kindOf(n), said = n.waits || tone === 'danger' ? tone : undefined
            return <Row key={n.seq} lead={icon ? <Icon icon={icon} size="sm" tone={said} /> : <Glyph name={glyph} tone={said} />} title={n.title} sub={n.text} end={shortTime(n.at)} strong={n.seq > seen} badge={n.waits ? <span className="notices__waits">Waits for you</span> : undefined} opens={false} onSelect={() => show(n)}
              menu={[{ label: open, onSelect: () => show(n) }, { label: 'Take it off this list', lead: <Icon icon={X} size="sm" />, onSelect: () => void changeNotices({ take_off: n.seq }) }]} />
          })}
        </List>
      )}
    </Popover.Popup>
  )
}
