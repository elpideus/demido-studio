/* The tabs of the browser that is shown, and its tools: the same in its own window and beside a conversation. */
import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import { ArrowLeft, ArrowRight, BookmarkPlus, ChevronDown, Copy, CopyPlus, Download as DownloadIcon, Ellipsis, ExternalLink, Globe, Hand, History, KeyRound, MessageSquare, MessagesSquare, Plus, RotateCcw, RotateCw, Search, Star, X, ZoomIn } from 'lucide-react'
import { openOutside } from '@/data/outside'
import { toast } from '@/data/toasts'
import { Button, ContextMenu, Glyph, Icon, Menu, Tip, useOwnDocument, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { flat } from '@/features/sessions/said'
import { AddressBox } from './address'
import { DownloadRows } from './downloads'
import { isMarked, mark, useClosed, useKept } from './kept'
import { actOf, type Pressed } from './keys'
import { useSigns, type Live } from './live'
import { blank, broken, host, nameOfTab } from './words'

/** What else the window around the browser can do: only what is there is offered. */
export interface Around { onAsk?: () => void; asking?: boolean; onHistory?: () => void; onSigns?: () => void; onPlace?: (owner: string) => void; onSession?: () => void }

export type Controls = ReturnType<typeof useControls>

/** What the person can do with the browser, by a button, a menu or a key. */
export function useControls(live: Live, around: Around = {}) {
  const box = useRef<HTMLInputElement>(null)
  const signs = useSigns(live.owner)
  const { tab, tabs, front } = live
  const isPage = Boolean(tab && !blank(tab.address) && !broken(tab.address))
  const marked = useKept((s) => Boolean(tab && isMarked(s.bookmarks, tab.address)))
  const closed = useClosed((s) => s.list.some((c) => c.owner === live.owner))
  const toAddress = () => { box.current?.focus(); box.current?.select() }
  const keep = () => { if (tab && isPage) toast(mark({ address: tab.address, title: tab.title }) ? 'Bookmarked.' : 'No longer a bookmark.') }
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
  return { ...around, box, signs, isPage, marked, closed, keep, press }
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
  const press = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return
    const at = tabs.findIndex((t) => t.id === front)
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
            ...(blank(t.address) || broken(t.address) ? [] : [
              { label: 'Duplicate', lead: <Icon icon={CopyPlus} size="sm" />, onSelect: () => live.newTab(t.address) },
              { label: 'Copy the address', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(t.address) },
              { label: 'In your own browser', lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => openOutside(t.address) },
            ]),
            { kind: 'sep' },
            { label: 'Close', hint: shown ? 'Ctrl+W' : undefined, lead: <Icon icon={X} size="sm" />, onSelect: () => close([t]) },
            { label: 'Close the others', disabled: tabs.length < 2, onSelect: () => close(tabs.filter((x) => x.id !== t.id)) },
            { label: 'Close those to the right', disabled: i === tabs.length - 1, onSelect: () => close(tabs.slice(i + 1)) },
          ]
          return (
            <ContextMenu key={t.id} items={menu}>
              <span role="presentation" className="br-strip__tab" data-shown={shown ? '' : undefined} onMouseDown={(e) => { if (e.button === 1) e.preventDefault() }} onAuxClick={(e) => { if (e.button === 1) close([t]) }}>
                <button type="button" role="tab" aria-selected={shown} tabIndex={shown ? 0 : -1} className="br-strip__name" title={blank(t.address) ? undefined : `${name}\n${t.address}`} onClick={() => live.activate(t.id)}>
                  {shown && live.loading ? <Glyph name="task-running" busy /> : <Icon icon={Globe} size="sm" />}<span dir="auto">{name}</span>
                </button>
                <button type="button" className="br-strip__close" tabIndex={-1} aria-label={`Close ${name}`} onClick={() => close([t])}><Icon icon={X} size="sm" /></button>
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
        : <Tip label="Reload (Ctrl+R)" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Reload" disabled={!tab || blank(tab.address)} onClick={live.reload}><Icon icon={RotateCw} /></Button></Tip>}
      <AddressBox live={live} box={c.box}>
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
  const newest = downloads.find((d) => d.state === 'downloading')?.id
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
