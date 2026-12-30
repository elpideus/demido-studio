/* The address box: it says where the page is, takes an address or words to search for, and offers what the person has open,
   has kept or was on. */
import { useEffect, useId, useLayoutEffect, useMemo, useState, type KeyboardEvent, type ReactNode, type RefObject } from 'react'
import { AppWindow, Globe, History, LockOpen, Lock, Search, Star, type LucideIcon } from 'lucide-react'
import { Icon, Tip } from '@/ui'
import { SiteIcon } from './icon'
import { offers, type Offer } from './kept'
import type { Live } from './live'
import { blank, host, isAddress, readable } from './words'

const SIGN: Record<Offer['kind'], LucideIcon> = { tab: AppWindow, bookmark: Star, visit: History }

/** `big`: the one on the page of a new tab, which has nothing in it yet and nothing at its ends. */
export function AddressBox({ live, box, big, onSite, children }: { live: Live; box: RefObject<HTMLInputElement | null>; big?: boolean; onSite?: () => void; children?: ReactNode }) {
  const { tab, tabs, front } = live
  // A page the person sent for, or one that did not open, is known by where it was to go.
  const address = live.failed?.address || tab?.to || (tab && !blank(tab.address) ? tab.address : '')
  const [typed, setTyped] = useState<string | null>(null)
  const [open, setOpen] = useState(false)
  const [at, setAt] = useState(0)
  const list = useId()
  const editing = typed !== null
  useLayoutEffect(() => { if (editing) box.current?.select() }, [editing, box])
  // Another tab, another address: what was being typed was for the one before.
  useEffect(() => { setTyped(null); setOpen(false) }, [front])

  const words = (typed ?? '').trim()
  const others = useMemo(() => (open && words ? offers(words, tabs.filter((t) => t.id !== front)) : []), [open, words, tabs, front])
  const shown = open && words !== '' && words !== address

  const done = () => { setTyped(null); setOpen(false) }
  const go = (to: string, inNew = false) => { done(); if (inNew) live.newTab(to); else live.go(to) }
  const choose = (o: Offer, inNew = false) => {
    if (o.kind !== 'tab') return go(o.address, inNew)
    done()
    live.activate(o.id!)
    live.toPage()
  }
  const press = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing) return
    if (e.key === 'Enter') {
      e.preventDefault()
      if (shown && at > 0 && others[at - 1]) choose(others[at - 1], e.altKey)
      else if (words) go(words, e.altKey)
    } else if (e.key === 'Escape') {
      e.preventDefault()
      if (shown) setOpen(false)
      else { done(); if (!big) live.toPage() }
    } else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && words) {
      e.preventDefault()
      if (!shown) return setOpen(true)
      const n = others.length + 1
      setAt((i) => (i + (e.key === 'ArrowDown' ? 1 : -1) + n) % n)
    }
  }
  const secure = address.startsWith('https:'), plain = address.startsWith('http:')
  const sign = editing || !address ? Search : secure ? Lock : plain ? LockOpen : Globe
  const option = (i: number, sign: ReactNode, title: string, sub: string, end: string, onChoose: () => void) => (
    <li key={i} id={`${list}-${i}`} role="option" aria-selected={at === i} className="br-offers__one" onPointerMove={() => setAt(i)} onMouseDown={(e) => e.preventDefault()} onClick={onChoose}>
      {sign}<span className="br-offers__title" dir="auto">{title}</span>{sub && <span className="br-offers__sub">{sub}</span>}{end && <span className="br-offers__end">{end}</span>}
    </li>
  )

  return (
    <div className="br-address" data-big={big ? '' : undefined} data-open={shown ? '' : undefined}>
      <Tip label={secure ? 'The connection is private. Press for more about this site' : plain ? 'The connection is not private: others on the way can read it' : 'Search, or go to an address'}>
        {onSite && !editing && (secure || plain)
          ? <button type="button" className="br-address__sign" data-plain={plain ? '' : undefined} aria-label={`About this site. ${secure ? 'Private connection' : 'Connection not private'}`} onClick={onSite}><Icon icon={sign} size="sm" /></button>
          : <span className="br-address__sign" data-plain={plain && !editing ? '' : undefined}><Icon icon={sign} size="sm" label={editing || !address ? undefined : secure ? 'Private connection' : plain ? 'Connection not private' : undefined} /></span>}
      </Tip>
      <input ref={box} type="text" inputMode="url" role="combobox" aria-label={big ? 'Search or go to' : 'Address'} placeholder="Search or type an address" value={typed ?? readable(address)} title={editing ? undefined : address || undefined}
        aria-expanded={shown} aria-controls={list} aria-autocomplete="list" aria-activedescendant={shown ? `${list}-${at}` : undefined} spellCheck={false} autoComplete="off" autoCapitalize="off"
        // The first press chooses all of it, to type over; the next puts the caret where it is.
        onMouseDown={(e) => { if (!editing && e.button === 0) { e.preventDefault(); e.currentTarget.focus() } }}
        onFocus={() => setTyped((t) => t ?? address)} onBlur={() => (big ? setOpen(false) : done())} onKeyDown={press}
        onChange={(e) => { setTyped(e.target.value); setOpen(true); setAt(0) }} />
      {children}
      {shown && (
        <ul id={list} role="listbox" aria-label="What it could be" className="br-offers">
          {isAddress(words) ? option(0, <Icon icon={Globe} size="sm" />, `Go to ${words}`, '', '', () => go(words)) : option(0, <Icon icon={Search} size="sm" />, words, 'Search the web', '', () => go(words))}
          {others.map((o, i) => option(i + 1, <SiteIcon icon={o.icon} or={SIGN[o.kind]} />, o.title || host(o.address), readable(o.address), o.kind === 'tab' ? 'Open now' : '', () => choose(o)))}
        </ul>
      )}
    </div>
  )
}
