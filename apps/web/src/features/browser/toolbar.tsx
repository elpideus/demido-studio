/* The tabs of the browser that is shown, and its tools: the same in its own window and beside a conversation. */
import { useEffect, useRef, useState, type DragEvent, type KeyboardEvent } from 'react'
import { ArrowLeft, ArrowRight, BookmarkPlus, ChevronDown, Copy, CopyPlus, Download as DownloadIcon, Ellipsis, ExternalLink, FileDown, Globe, Hand, History, Info, KeyRound, MessageCircleQuestion, MessageSquare, MessagesSquare, Pin, PinOff, Plus, Printer, RotateCcw, RotateCw, ScrollText, Search, Star, Volume2, VolumeX, X, ZoomIn } from 'lucide-react'
import type { TabFacts } from '@/data/browser'
import { openOutside } from '@/data/outside'
import { Button, ContextMenu, Glyph, Icon, Menu, Tip, useOwnDocument, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { flat } from '@/features/sessions/said'
import { AddressBox } from './address'
import { DownloadRows } from './downloads'
import { SiteIcon } from './icon'
import { mark, markOf, useClosed, useKept } from './kept'
import { actOf, type Pressed } from './keys'
import { useSigns, type Live } from './live'
import { LogDialog, printPage, savePage, SiteDialog } from './page'
import { blank, broken, host, nameOfTab } from './words'

/** What else the window around the browser can do: only what is there is offered. */
export interface Around { onAsk?: () => void; asking?: boolean; onHistory?: () => void; onSigns?: () => void; onPlace?: (owner: string) => void; onSession?: () => void }

export type Controls = ReturnType<typeof useControls>

/** What the person can do with the browser, by a button, a menu or a key. */
export function useControls(live: Live, around: Around = {}) {
  const box = useRef<HTMLInputElement>(null)
  const signs = useSigns(live.owner)
  const paper = useOwnDocument()
  /** What is shown of the page over all of it. */
  const [about, setAbout] = useState<'site' | 'log' | null>(null)
  const { tab, tabs, front } = live
  const isPage = Boolean(tab && !blank(tab.address) && !broken(tab.address))
  const marked = useKept((s) => Boolean(tab && markOf(s.bookmarks, tab.address)))
  const closed = useClosed((s) => s.list.some((c) => c.owner === live.owner))
  const toAddress = () => { box.current?.focus(); box.current?.select() }
  const keep = () => { if (tab && isPage) void mark({ address: tab.address, title: tab.title }) }
  const next = (by: number) => { const at = tabs.findIndex((t) => t.id === front); if (tabs.length > 1) live.activate(tabs[(at + by + tabs.length) % tabs.length].id) }

  /** Does what a key press means; false for one that means nothing here. */
  const press = (e: Pressed): boolean => {
    const act = actOf(e)
    switch (act) {
      case null: return false
      case 'new': live.newTab(); return true
      case 'close': if (front) live.closeTab(front); return true
      case 'reopen': live.reopen(); return true
      case 'address': toAddress(); return true
      case 'reload': live.reload(); return true
      case 'reload-fresh': live.reload(true); return true
      case 'print': if (isPage) printPage(live.owner, paper); return true
      case 'find': if (isPage) live.openFind(); return true
      case 'found-next': case 'found-before': if (live.finding?.text) live.find(live.finding.text, act === 'found-before'); else if (isPage) live.openFind(); return true
      case 'tab-next': next(1); return true
      case 'tab-before': next(-1); return true
      case 'tab-last': if (tabs.length) live.activate(tabs[tabs.length - 1].id); return true
      case 'bookmark': keep(); return true
      case 'history': around.onHistory?.(); return Boolean(around.onHistory)
      case 'larger': live.zoomBy(1); return true
      case 'smaller': live.zoomBy(-1); return true
      case 'as-made': live.zoomBy(0); return true
      case 'back': live.back(); return true
      case 'forward': live.forward(); return true
      case 'stop': if (live.loading) live.stop(); return live.loading
      default: { const t = tabs[Number(act.slice(4)) - 1]; if (t) live.activate(t.id); return true }
    }
  }
  return { ...around, box, signs, isPage, marked, closed, keep, press, about, setAbout, print: () => printPage(live.owner, paper) }
}

// ───────── the tabs ─────────

export function Strip({ live }: { live: Live }) {
  const { tabs, front } = live
  const row = useRef<HTMLDivElement>(null)
  /** The keyboard is on the tab in front, and goes with it. */
  const goesWith = useRef(false)
  // The one in front is in view, however many there are.
  useEffect(() => {
    const tab = row.current?.querySelector<HTMLElement>('[aria-selected="true"]')
    tab?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' })
    if (goesWith.current) { goesWith.current = false; tab?.focus() }
  }, [front, tabs.length])
  // And stays in view as the window is made narrower.
  useEffect(() => {
    const el = row.current
    if (!el) return
    const seen = new ResizeObserver(() => el.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' }))
    seen.observe(el)
    return () => seen.disconnect()
  }, [])
  /** The tab that is dragged along the row, and where it would go. */
  const lifted = useRef<TabFacts | null>(null)
  const [drop, setDrop] = useState<{ id: string; side: 'before' | 'after' } | null>(null)
  const lift = (e: DragEvent, t: TabFacts) => {
    lifted.current = t
    e.dataTransfer.effectAllowed = 'copyMove'
    // What is told outside is only where the page is, as a link.
    if (!blank(t.address) && !broken(t.address)) { e.dataTransfer.setData('text/uri-list', t.address); e.dataTransfer.setData('text/plain', t.address) }
    else e.dataTransfer.setData('text/plain', '')
  }
  const over = (e: DragEvent, t: TabFacts) => {
    if (!lifted.current || lifted.current.pinned !== t.pinned) return setDrop(null)
    e.preventDefault()
    e.dataTransfer.dropEffect = 'move'
    const r = e.currentTarget.getBoundingClientRect(), side = (e.clientX < r.left + r.width / 2) === (getComputedStyle(e.currentTarget).direction !== 'rtl') ? 'before' : 'after'
    if (drop?.id !== t.id || drop.side !== side) setDrop({ id: t.id, side })
  }
  const put = (e: DragEvent, i: number) => {
    if (!lifted.current || !drop) return
    e.preventDefault()
    const before = drop.side === 'before' ? tabs[i].id : tabs[i + 1]?.id ?? null
    if (before !== lifted.current.id && drop.id !== lifted.current.id) live.move(lifted.current.id, before)
    lifted.current = null
    setDrop(null)
  }
  const press = (e: KeyboardEvent) => {
    const at = tabs.findIndex((t) => t.id === front)
    // With Shift it takes the tab along, among those that are pinned as it is.
    if (e.ctrlKey && e.shiftKey && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) {
      e.preventDefault()
      const to = at + (e.key === 'ArrowRight' ? 1 : -1)
      if (tabs[to]?.pinned === tabs[at]?.pinned) { goesWith.current = true; live.move(front!, (e.key === 'ArrowRight' ? tabs[to + 1]?.id : tabs[to]?.id) ?? null) }
      return
    }
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return
    const to = e.key === 'ArrowRight' ? Math.min(tabs.length - 1, at + 1) : e.key === 'ArrowLeft' ? Math.max(0, at - 1) : e.key === 'Home' ? 0 : e.key === 'End' ? tabs.length - 1 : -1
    if (to < 0 && e.key !== 'Delete') return
    e.preventDefault()
    if (to === at) return
    goesWith.current = true
    if (to < 0) live.closeTab(front!)
    else live.activate(tabs[to].id)
  }
  return (
    <div className="br-strip">
      <div ref={row} className="br-strip__tabs" role="tablist" aria-label="Tabs" onKeyDown={press}
        onWheel={(e) => { if (!e.deltaX && row.current) row.current.scrollLeft += e.deltaY }}>
        {tabs.map((t, i) => {
          const name = nameOfTab(t), shown = t.id === front
          const close = (these: typeof tabs) => these.forEach((x) => live.closeTab(x.id))
          const menu: MenuEntry[] = [
            { label: 'New tab', hint: 'Ctrl+T', lead: <Icon icon={Plus} size="sm" />, onSelect: () => live.newTab() },
            { label: 'Reload', hint: shown ? 'Ctrl+R' : undefined, lead: <Icon icon={RotateCw} size="sm" />, disabled: blank(t.address), onSelect: () => (shown ? live.reload() : live.reloadOther(t.id)) },
            { label: t.pinned ? 'Unpin' : 'Pin', lead: <Icon icon={t.pinned ? PinOff : Pin} size="sm" />, onSelect: () => live.pin(t.id, !t.pinned) },
            ...(live.sound === 'on' ? [{ label: t.muted ? 'Unmute' : 'Mute', lead: <Icon icon={t.muted ? Volume2 : VolumeX} size="sm" />, onSelect: () => live.mute(t.id, !t.muted) }] : []),
            ...(blank(t.address) || broken(t.address) ? [] : [
              { label: 'Duplicate', lead: <Icon icon={CopyPlus} size="sm" />, onSelect: () => live.newTab(t.address) },
              { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(t.address) },
              { label: 'In your own browser', lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => openOutside(t.address) },
            ]),
            { kind: 'sep' },
            { label: 'Close', hint: shown ? 'Ctrl+W' : undefined, lead: <Icon icon={X} size="sm" />, onSelect: () => close([t]) },
            // Pinned ones stay: they are closed one by one.
            { label: 'Close the others', disabled: !tabs.some((x) => x.id !== t.id && !x.pinned), onSelect: () => close(tabs.filter((x) => x.id !== t.id && !x.pinned)) },
            { label: 'Close those to the right', disabled: !tabs.slice(i + 1).some((x) => !x.pinned), onSelect: () => close(tabs.slice(i + 1).filter((x) => !x.pinned)) },
          ]
          return (
            <ContextMenu key={t.id} items={menu}>
              <span role="presentation" className="br-strip__tab" data-shown={shown ? '' : undefined} data-pinned={t.pinned ? '' : undefined} data-waiting={t.waiting ? '' : undefined} data-drop={drop?.id === t.id ? drop.side : undefined}
                draggable onDragStart={(e) => lift(e, t)} onDragOver={(e) => over(e, t)} onDrop={(e) => put(e, i)} onDragEnd={() => { lifted.current = null; setDrop(null) }} onMouseDown={(e) => { if (e.button === 1) e.preventDefault() }} onAuxClick={(e) => { if (e.button === 1) close([t]) }}>
                <button type="button" role="tab" aria-selected={shown} tabIndex={shown ? 0 : -1} className="br-strip__name" aria-label={t.asks ? `${name}: it asks something` : t.pinned ? `${name}, pinned` : undefined} title={blank(t.address) ? undefined : `${name}\n${t.address}`} onClick={() => live.activate(t.id)}>
                  {t.asks ? <Icon icon={MessageCircleQuestion} size="sm" /> : t.loading ? <Glyph name="task-running" busy /> : <SiteIcon icon={t.icon} />}<span dir="auto">{name}</span>
                </button>
                {live.sound === 'on' && (t.plays || t.muted) && <button type="button" className="br-strip__sound" aria-label={t.muted ? `Unmute ${name}` : `Mute ${name}`} title={t.muted ? 'Muted' : 'It plays: press to mute it'} onClick={() => live.mute(t.id, !t.muted)}><Icon icon={t.muted ? VolumeX : Volume2} size="sm" /></button>}
                {!t.pinned && <button type="button" className="br-strip__close" tabIndex={-1} aria-label={`Close ${name}`} onClick={() => close([t])}><Icon icon={X} size="sm" /></button>}
              </span>
            </ContextMenu>
          )
        })}
      </div>
      <Tip label="New tab (Ctrl+T)" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="New tab" onClick={() => live.newTab()}><Icon icon={Plus} /></Button></Tip>
    </div>
  )
}

// ───────── the tools ─────────

export function Toolbar({ live, controls: c }: { live: Live; controls: Controls }) {
  const { tab, turn, own, zoom } = live
  const steps = (from: number, to: number): MenuEntry[] => live.steps.entries.slice(from, to).filter((s) => !blank(s.address))
    .map((s) => ({ label: flat(s.title || host(s.address), 48), hint: host(s.address), lead: <Icon icon={Globe} size="sm" />, onSelect: () => live.goTo(s) }))
  const percent = `${Math.round(zoom * 100)}%`
  const signs: MenuEntry[] = [
    { kind: 'label', label: own ? 'Your tabs, by their sign-ins' : 'The sign-ins this session uses' },
    ...c.signs.profiles.map((p) => ({
      label: p.private ? 'Private: nothing of yours' : p.name, checked: p.id === c.signs.profile,
      onSelect: () => { if (p.id !== c.signs.profile) { if (own) c.onPlace?.(`person:${p.id}`); else void c.signs.choose(p.id) } },
    })),
    ...(c.onSigns ? [{ kind: 'sep' as const }, { label: 'Sets of sign-ins…', lead: <Icon icon={KeyRound} size="sm" />, onSelect: c.onSigns }] : []),
  ]
  const more: MenuEntry[] = [
    { label: 'New tab', hint: 'Ctrl+T', lead: <Icon icon={Plus} size="sm" />, onSelect: () => live.newTab() },
    { label: 'Reopen the closed tab', hint: 'Ctrl+Shift+T', lead: <Icon icon={RotateCcw} size="sm" />, disabled: !c.closed, onSelect: live.reopen },
    { kind: 'sep' },
    { label: 'Find in the page', hint: 'Ctrl+F', lead: <Icon icon={Search} size="sm" />, disabled: !c.isPage, onSelect: live.openFind },
    { kind: 'more', label: 'Size', hint: percent, lead: <Icon icon={ZoomIn} size="sm" />, items: [
      { label: 'Larger', hint: 'Ctrl++', stays: true, onSelect: () => live.zoomBy(1) },
      { label: 'Smaller', hint: 'Ctrl+-', stays: true, onSelect: () => live.zoomBy(-1) },
      { label: 'As the site made it', hint: 'Ctrl+0', disabled: zoom === 1, onSelect: () => live.zoomBy(0) },
    ] },
    ...(c.signs.profile && (!own || c.onPlace) ? [{ kind: 'more' as const, label: 'Sign-ins', hint: c.signs.name, lead: <Icon icon={KeyRound} size="sm" />, items: signs }] : []),
    { kind: 'sep' },
    { label: c.marked ? 'Take the bookmark off' : 'Bookmark this page', hint: 'Ctrl+D', lead: <Icon icon={BookmarkPlus} size="sm" />, disabled: !c.isPage, onSelect: c.keep },
    ...(c.onHistory ? [{ label: 'History', hint: 'Ctrl+H', lead: <Icon icon={History} size="sm" />, onSelect: c.onHistory }] : []),
    { kind: 'sep' },
    { label: 'Print…', hint: 'Ctrl+P', lead: <Icon icon={Printer} size="sm" />, disabled: !c.isPage, onSelect: c.print },
    { kind: 'more', label: 'Save the page', lead: <Icon icon={FileDown} size="sm" />, items: [
      { label: 'As a PDF', disabled: !c.isPage, onSelect: () => void savePage(live.owner, 'pdf') },
      { label: 'As a picture of all of it', disabled: !c.isPage, onSelect: () => void savePage(live.owner, 'picture') },
    ] },
    { label: 'This site…', lead: <Icon icon={Info} size="sm" />, disabled: !c.isPage, onSelect: () => c.setAbout('site') },
    { label: 'What the page did…', lead: <Icon icon={ScrollText} size="sm" />, disabled: !tab, onSelect: () => c.setAbout('log') },
    { kind: 'sep' },
    { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, disabled: !c.isPage, onSelect: () => void copyText(tab!.address) },
    { label: 'In your own browser', lead: <Icon icon={ExternalLink} size="sm" />, disabled: !c.isPage, onSelect: () => openOutside(tab!.address) },
    ...(c.onSession ? [{ kind: 'sep' as const }, { label: 'Its session', lead: <Icon icon={MessageSquare} size="sm" />, onSelect: c.onSession }] : []),
  ]
  return (
    <div className="br-tools" role="toolbar" aria-label="Browser">
      <ContextMenu items={steps(0, Math.max(0, live.steps.at)).reverse()}>
        <Tip label="Back (right click: where the tab was)" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Back" disabled={!live.canBack} onClick={live.back}><Icon icon={ArrowLeft} /></Button></Tip>
      </ContextMenu>
      <ContextMenu items={live.steps.at < 0 ? [] : steps(live.steps.at + 1, live.steps.entries.length)}>
        <Tip label="Forward (right click: where the tab was after)" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Forward" disabled={!live.canForward} onClick={live.forward}><Icon icon={ArrowRight} /></Button></Tip>
      </ContextMenu>
      {live.loading
        ? <Tip label="Stop (Escape)" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Stop" onClick={live.stop}><Icon icon={X} /></Button></Tip>
        : <Tip label="Reload (Ctrl+R)" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Reload" disabled={!tab || blank(tab.address)} onClick={(e) => live.reload(e.shiftKey)}><Icon icon={RotateCw} /></Button></Tip>}
      <AddressBox live={live} box={c.box} onSite={c.isPage ? () => c.setAbout('site') : undefined}>
        {zoom !== 1 && <Tip label="As the site made it (Ctrl+0)" side="bottom"><button type="button" className="br-address__zoom" onClick={() => live.zoomBy(0)}>{percent}</button></Tip>}
        {c.isPage && <Tip label={c.marked ? 'Take the bookmark off (Ctrl+D)' : 'Bookmark this page (Ctrl+D)'} side="bottom"><Button size="sm" variant="ghost" iconOnly className="br-address__star" aria-label="Bookmark" pressed={c.marked} onClick={c.keep}><Icon icon={Star} size="sm" /></Button></Tip>}
      </AddressBox>
      {!own && <Tip label={turn.held ? 'Give the browser back to Demido' : 'Keep the browser to yourself: Demido waits until you give it back'} side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label={turn.held ? 'Give the browser back to Demido' : 'Keep the browser to yourself'} pressed={turn.held} onClick={() => live.hold(!turn.held)}><Icon icon={Hand} /></Button></Tip>}
      {c.signs.profile && (!own || c.onPlace) && (
        <Menu align="end" items={signs} trigger={<button type="button" className="br-tools__signs" aria-label={`Sign-ins: ${c.signs.name}`} title={own ? 'Your tabs, by the sign-ins they use' : 'The sign-ins this session’s browser uses'}><Icon icon={KeyRound} size="sm" /><span>{c.signs.name}</span><Icon icon={ChevronDown} size="sm" /></button>} />
      )}
      <span className="br-tools__find"><Tip label="Find in the page (Ctrl+F)" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Find in the page" disabled={!c.isPage} pressed={Boolean(live.finding)} onClick={() => (live.finding ? live.closeFind() : live.openFind())}><Icon icon={Search} /></Button></Tip></span>
      <Downloads live={live} />
      {c.onAsk && <Tip label="Ask about this page, beside it" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Ask about this page" disabled={!c.isPage && !c.asking} pressed={c.asking} onClick={c.onAsk}><Icon icon={MessagesSquare} /></Button></Tip>}
      <Menu align="end" items={more} trigger={<Button size="sm" variant="ghost" iconOnly aria-label="More of the browser"><Icon icon={Ellipsis} /></Button>} />
      {c.about === 'site' && <SiteDialog live={live} profile={c.signs.profile} onClose={() => c.setAbout(null)} />}
      {c.about === 'log' && <LogDialog live={live} onClose={() => c.setAbout(null)} />}
    </div>
  )
}

/** The downloads of this browser, under their button, which is there once there is one. A new one shows itself. */
function Downloads({ live }: { live: Live }) {
  const { downloads } = live
  const [open, setOpen] = useState(false)
  const root = useRef<HTMLSpanElement>(null)
  const button = useRef<HTMLButtonElement>(null)
  const page = useOwnDocument()
  const newest = downloads.find((d) => d.many || d.state === 'downloading')?.id
  useEffect(() => { if (newest) setOpen(true) }, [newest])
  useEffect(() => {
    if (!open) return
    const away = (e: Event) => { if (!root.current?.contains(e.target as Node)) setOpen(false) }
    page.addEventListener('pointerdown', away, true)
    return () => page.removeEventListener('pointerdown', away, true)
  }, [open, page])
  if (!downloads.length) return null
  const coming = downloads.some((d) => d.state === 'downloading')
  return (
    <span ref={root} className="br-tools__downloads" onKeyDown={(e) => { if (e.key === 'Escape' && open) { e.preventDefault(); setOpen(false); button.current?.focus() } }}>
      <Tip label={coming ? 'Downloading' : 'Downloads'} side="bottom">
        <button ref={button} type="button" className="d-button d-button--ghost d-button--sm d-button--icon" aria-label="Downloads" aria-expanded={open} onClick={() => setOpen(!open)}>{coming ? <Glyph name="task-running" busy /> : <Icon icon={DownloadIcon} />}</button>
      </Tip>
      {open && <div className="br-sheet" role="dialog" aria-label="Downloads"><DownloadRows list={downloads} onForgot={live.forgot} /></div>}
    </span>
  )
}
