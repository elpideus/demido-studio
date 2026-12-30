/* A tab with no page yet: a search box, and where the person may want to go from here. */
import { useEffect, useRef, type ReactNode } from 'react'
import { Copy, ExternalLink, History, Trash2 } from 'lucide-react'
import { isPerson } from '@/data/browser'
import { Button, ContextMenu, Icon, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { inFront } from '@/ui/keys'
import { Face } from '@/ui/list'
import { AddressBox } from './address'
import { SiteIcon } from './icon'
import { forget, mostUsed, named, pagesOf, takeOff, useKept } from './kept'
import type { Live } from './live'
import { host } from './words'

/** `front`: it takes the keyboard as it comes, as a new tab does in every browser; beside a conversation it does not. */
export function Start({ live, front, onHistory }: { live: Live; front?: boolean; onHistory?: () => void }) {
  const box = useRef<HTMLInputElement>(null)
  const { visits, bookmarks } = useKept()
  const own = isPerson(live.owner), secret = live.owner === 'person:private'
  useEffect(() => {
    // Not from somebody who goes through the tabs with the arrows, or writes in the search box at the left.
    const at = box.current?.ownerDocument.activeElement
    if (front && inFront(box.current) && !at?.closest('[role="tablist"], .scr__side input')) box.current?.focus({ preventScroll: true })
  }, [front, live.front])
  const most = own && !secret ? mostUsed(visits, 8) : []
  // Not what is under "most used" already.
  const last = own && !secret ? visits.filter((v) => !most.some((m) => m.address === v.address)).slice(0, 5) : []
  const menu = (address: string, off: string, take: () => void): MenuEntry[] => [
    { label: 'Open in a new tab', lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => live.newTab(address) },
    { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(address) },
    { kind: 'sep' },
    { label: off, lead: <Icon icon={Trash2} size="sm" />, onSelect: take },
  ]
  // What lies loose at the top, and then what is in the folders: the first of them in their order.
  const marks = [...pagesOf(bookmarks).filter((b) => b.folder === null), ...pagesOf(bookmarks).filter((b) => b.folder !== null)].slice(0, 12)
  const tile = (at: { address: string; title: string; icon?: string | null }, items: MenuEntry[]) => (
    <ContextMenu key={at.address} items={items}>
      <button type="button" className="br-start__tile" title={`${named(at)}\n${at.address}`} onClick={() => live.go(at.address)} onAuxClick={(e) => { if (e.button === 1) live.newTab(at.address) }}>
        {at.icon ? <span className="br-start__icon"><SiteIcon icon={at.icon} /></span> : <Letter of={at.address} />}<span className="br-start__name" dir="auto">{named(at)}</span>
      </button>
    </ContextMenu>
  )
  return (
    <div className="br-start">
      <AddressBox live={live} box={box} big />
      {secret && <p className="br-start__note">Private: nothing of yours is in these tabs, and what they keep is gone when they close.</p>}
      {most.length > 0 && <Part title="Most used"><div className="br-start__tiles">{most.map((v) => tile(v, menu(v.address, 'Forget this page', () => void forget({ address: v.address }))))}</div></Part>}
      {own && marks.length > 0 && <Part title="Bookmarks"><div className="br-start__tiles">{marks.map((b) => tile(b, menu(b.address, 'Take the bookmark off', () => void takeOff(b))))}</div></Part>}
      {last.length > 0 && (
        <Part title="What you were on" end={onHistory && <Button size="sm" variant="ghost" onClick={onHistory}><Icon icon={History} size="sm" />All of it</Button>}>
          <ul className="br-start__last">
            {last.map((v) => (
              <li key={v.address}><ContextMenu items={menu(v.address, 'Forget this page', () => void forget({ address: v.address }))}>
                <button type="button" title={v.address} onClick={() => live.go(v.address)} onAuxClick={(e) => { if (e.button === 1) live.newTab(v.address) }}>
                  <SiteIcon icon={v.icon} /><span className="br-start__name" dir="auto">{named(v)}</span><span className="br-start__site">{host(v.address)}</span>
                </button>
              </ContextMenu></li>
            ))}
          </ul>
        </Part>
      )}
    </div>
  )
}

function Part({ title, end, children }: { title: string; end?: ReactNode; children: ReactNode }) {
  return <section className="br-start__part"><header><h2>{title}</h2>{end}</header>{children}</section>
}

/** A site's own letter, on a colour that is always its own, while its picture is not known. */
function Letter({ of }: { of: string }) {
  const site = host(of)
  return <Face name={[...site].find((c) => /[\p{L}\p{N}]/u.test(c)) ?? site} seed={site} />
}
