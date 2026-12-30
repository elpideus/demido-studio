/* Thin React wrappers around the brand components (brand/css/components). They add no styles of their own:
   the look lives in the brand kit, so the kit page and the app cannot drift apart. */
import { Children, createContext, type ComponentProps, type CSSProperties, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent, type ReactNode, useCallback, useContext, useEffect, useId, useInsertionEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type RefObject } from 'react'
import { Dialog as BaseDialog } from '@base-ui/react/dialog'
import { Menu as BaseMenu } from '@base-ui/react/menu'
import { ContextMenu as BaseContextMenu } from '@base-ui/react/context-menu'
import { Tooltip as BaseTooltip } from '@base-ui/react/tooltip'
import { Popover as BasePopover } from '@base-ui/react/popover'
import { Check, ChevronDown, ChevronRight, Info } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { selectedSource } from './formulas'
import { rowsAround, tooWide } from './room'

/** Where menus, tooltips, popovers and dialogs open: the body of the document their window is in. A window taken out
    of Demido is a document of its own (DECISIONS I5); everywhere else it is this one's. */
export const LayerContext = createContext<HTMLElement | null>(null)
export function useLayer(): HTMLElement | undefined {
  return useContext(LayerContext) ?? undefined
}

/** The document this is drawn in, for what is asked of a whole one: a part by its id, whether it is on the screen. */
export function useOwnDocument(): Document {
  return useContext(LayerContext)?.ownerDocument ?? document
}

/** Whether the window this is drawn in is the one in front on the desktop. True where there is no desktop. */
export const FrontContext = createContext(true)
/** Whether the person has this before them: its window is in front, and the page it is in is on the screen and has the
    keyboard. A message that comes while they are elsewhere was not read by them. */
export function useAttended(): boolean {
  const front = useContext(FrontContext)
  const doc = useOwnDocument()
  const listen = useCallback((l: () => void) => {
    const page = doc.defaultView
    page?.addEventListener('focus', l)
    page?.addEventListener('blur', l)
    doc.addEventListener('visibilitychange', l)
    return () => { page?.removeEventListener('focus', l); page?.removeEventListener('blur', l); doc.removeEventListener('visibilitychange', l) }
  }, [doc])
  const here = useSyncExternalStore(listen, () => doc.visibilityState === 'visible' && doc.hasFocus())
  return front && here
}

export const cx = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(' ')

// ───────────── motion helpers ─────────────
/** What was shown stays a moment after it goes, marked as leaving, so it can leave the way it came. */
export function useLeaving<T>(value: T | null, ms = 200): [T | null, boolean] {
  const [shown, setShown] = useState<T | null>(value)
  const last = useRef(value)
  useEffect(() => {
    if (value !== null) { last.current = value; setShown(value); return }
    const t = setTimeout(() => setShown(null), ms)
    return () => clearTimeout(t)
  }, [value, ms])
  return value !== null ? [value, false] : [shown === null ? null : last.current, shown !== null]
}

/** A ref for a list whose new items come in with motion (CSS: `[data-live] > *` with `@starting-style`). Items
    already there when it appears do not: it turns live a moment after it is put on the screen. */
export function useLiveList(ms = 400) {
  return useCallback((el: HTMLElement | null) => {
    if (!el) return
    el.removeAttribute('data-live')
    setTimeout(() => el.setAttribute('data-live', ''), ms)
  }, [ms])
}

// ───────────── icon and glyph ─────────────
type Tone = 'live' | 'caution' | 'danger'
const toned = (tone?: Tone) => (tone === 'live' ? 'var(--d-color-accent-base)' : tone ? `var(--d-color-${tone}-base)` : undefined)

export function Icon({ icon: I, size, label, tone }: { icon: LucideIcon; size?: 'sm' | 'lg' | 'xl'; label?: string; tone?: Tone }) {
  return (
    <span className={cx('d-icon', size && `d-icon--${size}`)} style={tone && { color: toned(tone) }} role={label ? 'img' : undefined} aria-label={label} aria-hidden={label ? undefined : true}>
      <I />
    </span>
  )
}

/** A sentence of the core's with the commands in it, written between `backticks`, drawn as commands. */
export const coded = (text: string) => text.split(/`([^`]+)`/).map((x, i) => (i % 2 ? <code key={i}>{x}</code> : x))

export function Glyph({ name, label, busy, tone, size, style }: { name?: string; label?: string; busy?: boolean; tone?: Tone; size?: string; style?: CSSProperties }) {
  const color = toned(tone)
  return (
    <span
      className="d-glyph"
      data-glyph={name}
      data-busy={busy ? '' : undefined}
      role={label ? 'img' : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
      style={{ ...(color ? { color } : null), ...(size ? ({ '--d-glyph-size': size } as CSSProperties) : null), ...style }}
    />
  )
}

// ───────────── button ─────────────
type ButtonProps = ComponentProps<'button'> & {
  variant?: 'primary' | 'ghost' | 'danger'
  size?: 'sm' | 'lg'
  iconOnly?: boolean
  pressed?: boolean
}
export function Button({ variant, size, iconOnly, pressed, className, type = 'button', ...rest }: ButtonProps) {
  return (
    <button
      type={type}
      className={cx('d-button', variant && `d-button--${variant}`, size && `d-button--${size}`, iconOnly && 'd-button--icon', className)}
      aria-pressed={pressed}
      {...rest}
    />
  )
}

// ───────────── tooltip ─────────────
/** Which way what the rail or the dock opens goes (its tooltips, its popups): away from the side it is on. The rail is
    at the left; a theme may put the desktop's dock on any side (DECISIONS I7). */
export const RailSide = createContext<'top' | 'right' | 'bottom' | 'left'>('right')
/** A label for what the pointer is on. What another part hands it (a `ContextMenu` around it hands it the right click)
    goes on to the thing itself. */
export function Tip({ label, children, side = 'top', ...on }: { label: ReactNode; children: React.ReactElement; side?: 'top' | 'right' | 'bottom' | 'left' }) {
  const layer = useLayer()
  return (
    <BaseTooltip.Root>
      <BaseTooltip.Trigger {...on} render={children} />
      <BaseTooltip.Portal container={layer}>
        <BaseTooltip.Positioner side={side} sideOffset={6}>
          <BaseTooltip.Popup className="d-tooltip app-pop">{label}</BaseTooltip.Popup>
        </BaseTooltip.Positioner>
      </BaseTooltip.Portal>
    </BaseTooltip.Root>
  )
}
export const TooltipProvider = BaseTooltip.Provider

// ───────────── menu ─────────────
export type MenuEntry =
  | { kind?: 'item'; label: ReactNode; hint?: ReactNode; lead?: ReactNode; onSelect?: () => void; checked?: boolean; danger?: boolean; disabled?: boolean; /** Pressing it does not close the menu: one of several to choose. */ stays?: boolean }
  | { kind: 'label'; label: string }
  | { kind: 'sep' }
  /** Opens a menu of its own, beside this one. `hint`: what is chosen in it. */
  | { kind: 'more'; label: string; hint?: ReactNode; lead?: ReactNode; items: MenuEntry[]; disabled?: boolean }
function MenuItem({ it }: { it: Extract<MenuEntry, { onSelect?: () => void }> }) {
  const parts = <>
    {it.lead ?? <span style={{ width: 0 }} />}
    <span>{it.label}</span>
    {it.hint && <span className="d-menu__hint">{it.hint}</span>}
  </>
  const how = { className: 'd-menu__item', onClick: it.onSelect, disabled: it.disabled, 'data-tone': it.danger ? 'danger' : undefined }
  // One that is chosen or not is an entry of another kind: only then is it read out as chosen.
  if (it.checked !== undefined) return <BaseMenu.CheckboxItem {...how} checked={it.checked} closeOnClick={!it.stays}>{parts}<span className="d-menu__tick" aria-hidden="true">{it.checked && <Icon icon={Check} size="sm" />}</span></BaseMenu.CheckboxItem>
  return <BaseMenu.Item {...how}>{parts}</BaseMenu.Item>
}

function MenuMore({ it }: { it: Extract<MenuEntry, { kind: 'more' }> }) {
  const layer = useLayer()
  return (
    <BaseMenu.SubmenuRoot disabled={it.disabled}>
      <BaseMenu.SubmenuTrigger className="d-menu__item" disabled={it.disabled}>
        {it.lead ?? <span style={{ width: 0 }} />}
        <span>{it.label}</span>
        {it.hint && <span className="d-menu__hint">{it.hint}</span>}
        <span className="d-menu__on"><Icon icon={ChevronRight} size="sm" /></span>
      </BaseMenu.SubmenuTrigger>
      <BaseMenu.Portal container={layer}>
        <BaseMenu.Positioner side="inline-end" align="start" sideOffset={2} alignOffset={-6} className="app-layer">
          <BaseMenu.Popup className="d-menu app-pop"><MenuItems items={it.items} /></BaseMenu.Popup>
        </BaseMenu.Positioner>
      </BaseMenu.Portal>
    </BaseMenu.SubmenuRoot>
  )
}

/** The entries of a menu, as one menu or another draws them (both share Base UI's menu parts). */
function MenuItems({ items }: { items: MenuEntry[] }) {
  return items.map((it, i) =>
    it.kind === 'sep' ? (
      <hr key={i} className="d-menu__sep" />
    ) : it.kind === 'label' ? (
      <p key={i} className="d-menu__label">{it.label}</p>
    ) : it.kind === 'more' ? (
      <MenuMore key={i} it={it} />
    ) : (
      <MenuItem key={i} it={it} />
    ),
  )
}

export function Menu({ trigger, items, align = 'start', side = 'bottom', onOpenChange, then }: { trigger: React.ReactElement; items: MenuEntry[]; align?: 'start' | 'center' | 'end'; side?: 'top' | 'bottom' | 'left' | 'right'; onOpenChange?: (open: boolean) => void; /** What has the keyboard once it is closed, in place of what opened it. */ then?: RefObject<HTMLElement | null> }) {
  const layer = useLayer()
  return (
    <BaseMenu.Root onOpenChange={onOpenChange}>
      <BaseMenu.Trigger render={trigger} />
      <BaseMenu.Portal container={layer}>
        <BaseMenu.Positioner align={align} side={side} sideOffset={6} className="app-layer"><MenuPopup items={items} then={then} /></BaseMenu.Positioner>
      </BaseMenu.Portal>
    </BaseMenu.Root>
  )
}

/** What had the keyboard when a menu or a dialog opened. A dialog opened from an entry of a menu outlives that menu: when
    it closes, the keyboard goes to what the menu itself was opened from. */
const openedFrom = new WeakMap<Element, Element>()
function stillThere(at: Element | null | undefined): HTMLElement | null {
  while (at && !at.isConnected) at = openedFrom.get(at.closest('.d-menu, .d-dialog') ?? at)
  return (at as HTMLElement | undefined) ?? null
}
/** What has the keyboard as this opens, which it does whenever `opens` changes, but not to false. It is looked up as an
    insertion effect: by the time of the others, a box in it with `autoFocus` has the keyboard already. */
function useOpener(opens: unknown) {
  const doc = useOwnDocument()
  const from = useRef<Element | null>(null)
  useInsertionEffect(() => { if (opens !== false) from.current = doc.activeElement === doc.body ? null : doc.activeElement }, [opens, doc])
  return from
}

/** The menu itself. `at`: opened by code, and again each time this changes; with `keyed`, its first entry is ready. */
function MenuPopup({ items, at, then }: { items: MenuEntry[]; at?: MenuPlace | null; then?: RefObject<HTMLElement | null> }) {
  const box = useRef<HTMLDivElement>(null)
  const from = useOpener(at)
  useLayoutEffect(() => { if (from.current && !box.current!.contains(from.current)) openedFrom.set(box.current!, from.current) }, [at, from])
  useEffect(() => {
    const page = box.current!.ownerDocument.defaultView
    if (!at?.keyed || !page) return
    // The menu takes the keyboard itself, in the next picture; its first entry then has it from there.
    const next = page.requestAnimationFrame(() => box.current?.querySelector<HTMLElement>('[role^="menuitem"]:not([aria-disabled="true"])')?.focus({ preventScroll: true }))
    return () => page.cancelAnimationFrame(next)
  }, [at])
  return <BaseMenu.Popup ref={box} finalFocus={then} className="d-menu app-pop"><MenuItems items={items} /></BaseMenu.Popup>
}

/** Where on the screen a menu opens. `keyed`: it was asked for by the keyboard (`byKey` in ui/keys.ts tells). */
export interface MenuPlace { x: number; y: number; keyed?: boolean }
/** A menu opened by code at a point on the screen, as a right-click's: closed by choosing, Escape or a press elsewhere. */
export function MenuAt({ at, items, onClose }: { at: MenuPlace | null; items: MenuEntry[]; onClose: () => void }) {
  const layer = useLayer()
  const anchor = at ? { getBoundingClientRect: () => DOMRect.fromRect({ x: at.x, y: at.y, width: 0, height: 0 }) } : undefined
  return (
    <BaseMenu.Root open={Boolean(at) && items.length > 0} onOpenChange={(open) => { if (!open) onClose() }}>
      <BaseMenu.Portal container={layer}>
        {/* `sticky`: with too little room under the point and over it, it moves until all of it is seen. */}
        <BaseMenu.Positioner anchor={anchor} align="start" side="bottom" sideOffset={2} collisionPadding={8} sticky className="app-layer"><MenuPopup items={items} at={at} /></BaseMenu.Positioner>
      </BaseMenu.Portal>
    </BaseMenu.Root>
  )
}

/** What a right click on `children` offers: a menu at the pointer, with the same entries and look as `Menu`.
    With no entries, the right click does what it would do anyway. */
export function ContextMenu({ items, children }: { items: MenuEntry[] | null | undefined; children: React.ReactElement }) {
  const layer = useLayer()
  if (!items || items.length === 0) return children
  return (
    <BaseContextMenu.Root>
      <BaseContextMenu.Trigger render={children} />
      <BaseContextMenu.Portal container={layer}>
        <BaseContextMenu.Positioner className="app-layer"><MenuPopup items={items} /></BaseContextMenu.Positioner>
      </BaseContextMenu.Portal>
    </BaseContextMenu.Root>
  )
}

/** The text selected inside an element, if any: what "Copy" copies before the whole of it. */
export function selectedWithin(el: Element | null): string {
  const sel = el?.ownerDocument.getSelection()
  if (!el || !sel || sel.isCollapsed || sel.rangeCount === 0) return ''
  return el.contains(sel.getRangeAt(0).commonAncestorContainer) ? selectedSource(sel)?.text ?? sel.toString() : ''
}

// ───────────── dialog ─────────────
/** A question or a form over the window. What stands in it is the same gap apart, a `form`'s own things too: nothing in it
    needs a margin. Closed, it gives the keyboard back to what opened it. */
/** Moves a dialog by its title, as a window is moved by its bar: what it lies over can be seen while it is answered. Its
    title always stays within reach, also when the window it is in is made smaller. A double press puts it back. */
function useMoves(box: RefObject<HTMLElement | null>) {
  const heard = useRef<(() => void) | null>(null)
  useEffect(() => () => heard.current?.(), [])
  const at = () => ({ x: parseFloat(box.current?.style.getPropertyValue('--moved-x') ?? '') || 0, y: parseFloat(box.current?.style.getPropertyValue('--moved-y') ?? '') || 0 })
  const put = (x: number, y: number) => {
    const el = box.current
    if (!el) return
    const page = el.ownerDocument.documentElement
    // From the middle, where the styles put it: as far as leaves a piece of its title on the page.
    const side = Math.max(0, (page.clientWidth + el.offsetWidth) / 2 - 96)
    const up = Math.max(0, (page.clientHeight - el.offsetHeight) / 2)
    const down = Math.max(0, (page.clientHeight + el.offsetHeight) / 2 - 56)
    el.style.setProperty('--moved-x', `${Math.min(side, Math.max(-side, x))}px`)
    el.style.setProperty('--moved-y', `${Math.min(down, Math.max(-up, y))}px`)
  }
  const press = (e: ReactPointerEvent<HTMLElement>) => {
    if (e.button !== 0) return
    const bar = e.currentTarget
    const start = { x: e.clientX, y: e.clientY }
    const from = at()
    let moving = false
    bar.setPointerCapture(e.pointerId)
    const move = (ev: PointerEvent) => {
      const by = { x: ev.clientX - start.x, y: ev.clientY - start.y }
      if (!moving && Math.hypot(by.x, by.y) < 4) return
      moving = true
      bar.setAttribute('data-moving', '')
      put(from.x + by.x, from.y + by.y)
    }
    const ends = ['pointerup', 'pointercancel', 'lostpointercapture'] as const
    const end = () => {
      bar.removeAttribute('data-moving')
      bar.removeEventListener('pointermove', move)
      for (const over of ends) bar.removeEventListener(over, end)
    }
    bar.addEventListener('pointermove', move)
    for (const over of ends) bar.addEventListener(over, end)
    if (heard.current) return
    const view = bar.ownerDocument.defaultView!
    const smaller = () => { const now = at(); if (now.x || now.y) put(now.x, now.y) }
    view.addEventListener('resize', smaller)
    heard.current = () => view.removeEventListener('resize', smaller)
  }
  // The keyboard stays in the box it is in: moving a dialog is not leaving what is typed.
  return { onPointerDown: press, onMouseDown: (e: ReactMouseEvent) => e.preventDefault(), onDoubleClick: () => put(0, 0) }
}

export function Dialog({ open, onOpenChange, title, text, children, actions, wide, full }: { open: boolean; onOpenChange: (open: boolean) => void; title: string; text?: ReactNode; children?: ReactNode; actions?: ReactNode; wide?: boolean; full?: boolean }) {
  const layer = useLayer()
  const from = useOpener(open)
  const box = useRef<HTMLElement | null>(null)
  const moves = useMoves(box)
  const back = () => {
    const now = box.current?.ownerDocument.activeElement
    // Closing it put the keyboard somewhere on purpose, or opened another dialog: it stays there.
    return now && now !== now.ownerDocument.body && !box.current!.contains(now) ? false : stillThere(from.current) ?? true
  }
  return (
    <BaseDialog.Root open={open} onOpenChange={onOpenChange}>
      <BaseDialog.Portal container={layer}>
        <BaseDialog.Backdrop className="app-scrim" />
        <BaseDialog.Popup ref={(el: HTMLDivElement | null) => { if (!el) return; box.current = el; if (from.current) openedFrom.set(el, from.current) }} finalFocus={back} className={cx('d-dialog app-dialog', wide && 'app-dialog--wide', full && 'app-dialog--full')}>
          <BaseDialog.Title className="d-dialog__title" {...(full ? {} : moves)}>{title}</BaseDialog.Title>
          {text && <BaseDialog.Description className="d-dialog__text">{text}</BaseDialog.Description>}
          {Children.toArray(children).length > 0 && <div className="d-dialog__body">{children}</div>}
          {actions && <div className="d-dialog__actions">{actions}</div>}
        </BaseDialog.Popup>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  )
}

// ───────────── tasks, steps ─────────────
/** One line of a list of what is to be done. */
export interface Task { id: string; label: string; state: 'pending' | 'running' | 'done' | 'failed' | 'needs-input' | 'skipped' | 'delegated'; meta?: string; children?: Task[] }
const TASK_LABEL: Record<Task['state'], string> = { pending: 'Pending', running: 'In progress', done: 'Done', failed: 'Failed', 'needs-input': 'Needs you', skipped: 'Skipped', delegated: 'With an agent' }
export function Tasks({ tasks }: { tasks: Task[] }) {
  return (
    <ul className="d-tasks">
      {tasks.map((t) => (
        <li key={t.id} className="d-task" data-state={t.state}>
          <div className="d-task__row">
            <span className="d-glyph" role="img" aria-label={TASK_LABEL[t.state]} />
            <span className="d-task__label">{t.label}</span>
            {t.meta && <span className="d-task__meta">{t.meta}</span>}
          </div>
          {t.children && <Tasks tasks={t.children} />}
        </li>
      ))}
    </ul>
  )
}

/** What a model did in one step: `what` in words, `code` the thing itself, opened to what it asked for and what came back. */
export interface Step { id: string; state: 'running' | 'done' | 'failed' | 'needs-input'; what: string; code?: string; meta: string; request?: string; output?: string }
export function StepRow({ step }: { step: Step }) {
  return (
    <details className="d-step" data-state={step.state}>
      <summary>
        <span className="d-glyph" role="img" aria-label={step.state === 'running' ? 'In progress' : step.state === 'done' ? 'Done' : step.state === 'failed' ? 'Failed' : 'Needs you'} />
        <span className="d-step__what">
          {step.what} {step.code && <code>{step.code}</code>}
        </span>
        <span className="d-step__meta">{step.meta}</span>
      </summary>
      <div className="d-step__body">
        {step.request && (
          <>
            <p className="d-step__label">Request</p>
            <pre className="d-code"><code>{step.request}</code></pre>
          </>
        )}
        {step.output ? (
          <>
            <p className="d-step__label">Output</p>
            <pre className="d-code"><code>{step.output}</code></pre>
          </>
        ) : (
          <p className="d-text-secondary">Running. The output appears here.</p>
        )}
      </div>
    </details>
  )
}

// ───────────── signal, not built ─────────────
export function Signal({ level, children, actions }: { level: 'note' | 'caution' | 'warning' | 'error'; children: ReactNode; actions?: ReactNode }) {
  return (
    <div className="d-signal" data-level={level} role={level === 'error' ? 'alert' : 'note'}>
      <span className="d-signal__label">{level.toUpperCase()}</span>
      <div className="d-signal__body">
        {children}
        {actions && <div className="d-signal__actions">{actions}</div>}
      </div>
    </div>
  )
}
export function NotBuilt({ children, block, label = 'Not built yet' }: { children?: ReactNode; block?: boolean; label?: string }) {
  if (block)
    return (
      <div className="d-notbuilt d-notbuilt--block">
        <strong>
          <Glyph name="task-pending" />
          {label}
        </strong>
        <span>{children}</span>
      </div>
    )
  return (
    <span className="d-notbuilt">
      <Glyph name="task-pending" />
      {children ?? label}
    </span>
  )
}

// ───────────── form controls ─────────────
/** One of a few, side by side. Where their words have no room, the same choice is a menu behind the one that is chosen. */
export function Segmented<T extends string>({ value, onChange, options, label, small, fill }: { value: T; onChange: (v: T) => void; options: { value: T; label: ReactNode }[]; label: string; small?: boolean; fill?: boolean }) {
  const name = useId()
  const box = useRef<HTMLSpanElement>(null)
  const [menu, setMenu] = useState(false)
  // It is tried side by side each time, and put back before anything is painted: only so can it be known that there is room again.
  const look = () => {
    const el = box.current
    if (!el) return
    const was = el.hasAttribute('data-menu')
    el.removeAttribute('data-menu')
    const now = tooWide(el)
    el.toggleAttribute('data-menu', was)
    setMenu(now)
  }
  useLayoutEffect(look)
  useLayoutEffect(() => {
    const seen = new ResizeObserver(look)
    for (const el of [box.current!, ...rowsAround(box.current!).map(([row]) => row)]) seen.observe(el)
    return () => seen.disconnect()
  }, [])
  return (
    <span ref={box} className="d-segmented-room" data-menu={menu ? '' : undefined}>
      <div className={cx('d-segmented', small && 'd-segmented--sm', fill && 'd-segmented--fill')} role="radiogroup" aria-label={label}>
        {options.map((o) => (
          <label key={o.value}>
            <input type="radio" name={name} checked={value === o.value} onChange={() => onChange(o.value)} />
            <span>{o.label}</span>
          </label>
        ))}
      </div>
      {menu && <Menu items={options.map((o) => ({ label: o.label, checked: o.value === value, onSelect: () => onChange(o.value) }))}
        trigger={<Button size={small ? 'sm' : undefined}><span className="d-visually-hidden">{label}:</span>{' '}<span className="d-button__words">{options.find((o) => o.value === value)?.label ?? label}</span><Icon icon={ChevronDown} size="sm" /></Button>} />}
    </span>
  )
}
export function Switch({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return <input className="d-switch" type="checkbox" role="switch" aria-label={label} checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
}
/** A switch with its words beside it, for where no row says what it does (a dialog, a bar). */
export function Toggle({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <label className="app-toggle">
      <Switch checked={checked} onChange={onChange} label={label} disabled={disabled} />
      <span>{label}</span>
    </label>
  )
}
/** `group`: a heading over those that share it, in the order they come. */
export function Select<T extends string>({ value, onChange, options, label }: { value: T; onChange: (v: T) => void; options: { value: T; label: string; group?: string }[]; label: string }) {
  const groups = new Map<string, typeof options>()
  for (const o of options) groups.set(o.group ?? '', [...(groups.get(o.group ?? '') ?? []), o])
  const drawn = (of: typeof options) => of.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)
  return (
    <span className="d-select">
      <select className="d-input" aria-label={label} value={value} onChange={(e) => onChange(e.target.value as T)}>
        {[...groups].map(([name, of]) => (name ? <optgroup key={name} label={name}>{drawn(of)}</optgroup> : drawn(of)))}
      </select>
    </span>
  )
}
export function Slider({ value, onChange, min, max, step, label, format, mark }: { value: number; onChange: (v: number) => void; min: number; max: number; step: number; label: string; format: (v: number) => string; mark?: number }) {
  const pct = (v: number) => `${((v - min) / (max - min)) * 100}%`
  return (
    <div className="d-slider" style={{ flex: 1 }}>
      <input type="range" aria-label={label} min={min} max={max} step={step} value={value} onChange={(e) => onChange(Number(e.target.value))}
        style={{ '--d-slider-fill': pct(value), ...(mark !== undefined ? { '--d-slider-mark': pct(mark) } : null) } as CSSProperties} />
      <output className="d-slider__value">{format(value)}</output>
    </div>
  )
}

// ───────────── page scaffolding ─────────────
/** More about something, one press away: an ⓘ that opens a short read. Keeps screens to a line each. */
export function About({ children, label = 'About this', side = 'bottom' }: { children: ReactNode; label?: string; side?: 'top' | 'bottom' | 'right' | 'left' }) {
  const layer = useLayer()
  return (
    <BasePopover.Root>
      <BasePopover.Trigger className="d-button d-button--ghost d-button--sm d-button--icon d-about__button" aria-label={label}>
        <Icon icon={Info} size="sm" />
      </BasePopover.Trigger>
      <BasePopover.Portal container={layer}>
        <BasePopover.Positioner side={side} align="start" sideOffset={6} className="app-layer">
          <BasePopover.Popup className="d-menu app-pop d-about">{children}</BasePopover.Popup>
        </BasePopover.Positioner>
      </BasePopover.Portal>
    </BasePopover.Root>
  )
}

/** While a list is read: the shape of what is coming, shimmering calmly. Says "Loading" to a screen reader. */
export function Skeleton({ rows = 4, lead = false }: { rows?: number; lead?: boolean }) {
  return (
    <div className="d-skeleton" role="status" aria-label="Loading">
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="d-skeleton__row" style={{ '--_w': `${[78, 62, 70, 54, 66][i % 5]}%` } as CSSProperties}>
          {lead && <span className="d-skeleton__lead" />}
          <span className="d-skeleton__lines"><span /><span /></span>
        </div>
      ))}
    </div>
  )
}

/** Nothing here yet: a picture of what would be here, what it is in a few words, and the way to make one. */
export function Empty({ icon, title, text, action, compact }: { icon: LucideIcon; title: string; text?: ReactNode; action?: ReactNode; compact?: boolean }) {
  const inside = (
    <>
      <span className="d-empty__art" aria-hidden="true"><Icon icon={icon} size="xl" /></span>
      <p className="d-empty__title">{title}</p>
      {text && <p className="d-empty__text">{text}</p>}
      {action && <div className="d-empty__action">{action}</div>}
    </>
  )
  return compact ? <div className="d-empty d-empty--compact"><div className="d-empty__row">{inside}</div></div> : <div className="d-empty">{inside}</div>
}

/** A text's first sentence, with the rest one press away behind an ⓘ: for the notes cards carry. */
export function Brief({ text, className = 'd-text-secondary' }: { text: string | null | undefined; className?: string }) {
  if (!text) return null
  const cut = text.search(/[.;:](\s)/)
  if (cut < 20 || cut > text.length - 12) return <p className={className}>{text}</p>
  const first = text.slice(0, cut + 1).replace(/[;:]$/, '.')
  return <p className={cx(className, 'app-brief')}>{first}<About label="More about this">{text}</About></p>
}

export function Page({ title, lead, about, actions, children, narrow }: { title: string; lead?: ReactNode; about?: ReactNode; actions?: ReactNode; children: ReactNode; narrow?: boolean }) {
  return (
    <div className="app-page">
      <div className={cx('app-page__inner', narrow && 'app-page__inner--narrow')}>
        <header className="app-page__head">
          <div>
            <h1 className="d-type-title-2 app-page__title">{title}{about && <About label={`About ${title}`}>{about}</About>}</h1>
            {lead && <p className="app-page__lead">{lead}</p>}
          </div>
          {actions && <div className="app-page__actions">{actions}</div>}
        </header>
        {children}
      </div>
    </div>
  )
}
export function Section({ title, hint, about, action, children }: { title: string; hint?: ReactNode; about?: ReactNode; action?: ReactNode; children: ReactNode }) {
  // A hint longer than a glance goes behind the ⓘ: a section's head is one line.
  if (typeof hint === 'string' && hint.length > 64) { about = about ?? hint; hint = undefined }
  return (
    <section className="app-section">
      <header className="app-section__head">
        <h2 className="d-type-headline app-section__title">{title}{about && <About label={`About ${title.toLowerCase()}`}>{about}</About>}</h2>
        {hint && <span className="d-type-caption d-text-tertiary">{hint}</span>}
        {action && <span className="app-section__action">{action}</span>}
      </header>
      {children}
    </section>
  )
}
/** Name and value, a row each; a row may say more behind an ⓘ beside its name. */
export function Facts({ rows }: { rows: ([string, ReactNode] | [string, ReactNode, ReactNode])[] }) {
  return (
    <dl className="app-facts">
      {rows.map(([k, v, more]) => (
        <div key={k}><dt>{k}{more ? <About label={`About ${k.toLowerCase()}`} side="right">{more}</About> : null}</dt><dd>{v}</dd></div>
      ))}
    </dl>
  )
}
/** One of a few, each with a line that says what it means. For a few short words that need none: `Segmented`. */
export function Choices<T extends string>({ value, onChange, options, label }: { value: T; onChange: (v: T) => void; options: { value: T; label: string; text: string; icon?: LucideIcon }[]; label: string }) {
  const name = useId()
  return (
    <div className="d-choices" role="radiogroup" aria-label={label}>
      {options.map((o) => (
        <label key={o.value} className="d-choice">
          <input className="d-radio" type="radio" name={name} aria-label={o.label} aria-describedby={`${name}-${o.value}`} checked={o.value === value} onChange={() => onChange(o.value)} />
          <span className="d-choice__icon">{o.icon && <Icon icon={o.icon} />}</span>
          <span className="d-choice__text"><b>{o.label}</b><small id={`${name}-${o.value}`}>{o.text}</small></span>
        </label>
      ))}
    </div>
  )
}
/** One setting: its sign, its name, what it does and its control. `details`, behind an ⓘ beside the name: its default, its
    range and what it costs. `full`: the control takes the whole width, under the words (the theme picker). */
export function SettingRow({ icon, label, desc, details, changed, onReset, children, wide, full }: { icon?: LucideIcon; label: string; desc?: ReactNode; details?: ReactNode; changed?: boolean; onReset?: () => void; children?: ReactNode; wide?: boolean; full?: boolean }) {
  return (
    <ContextMenu items={onReset ? [{ label: 'Reset to the default', disabled: !changed, onSelect: onReset }] : null}>
    <div className={cx('d-setting', full && 'd-setting--full')}>
      {icon && <span className="d-setting__icon"><Icon icon={icon} /></span>}
      <div className="d-setting__text">
        <span className="d-setting__label">
          <span>{label}{details && <About label={`More about ${label}`}>{details}</About>}</span>
          {changed && <button type="button" className="d-setting__changed app-reset" onClick={onReset} title="Reset to default">Changed · Reset</button>}
        </span>
        {desc && <span className="d-setting__desc">{desc}</span>}
      </div>
      {children && <div className="d-setting__control" style={wide ? { width: '15rem' } : undefined}>{children}</div>}
    </div>
    </ContextMenu>
  )
}
