/* Demido adapts (DECISIONS I21): the window's parts, swapped while it runs for the person's changes.

   The build (changeable.ts) registers every module here as it loads, and draws every component a .tsx file exports
   through `draw`: Demido's own version, or the changed one while a change is on. A changed file comes compiled from the
   core (`/api/v1/window/files/<mark>.js`) and imports what it needs through `need`: the same React, the same stores and
   the same parts as the window that is running. A changed part that fails as it is drawn is put back as Demido's own,
   and the change is turned off and said to have failed, so a change can never leave the window broken.

   This file, the entry and the build's part are Demido's own: no change touches them. Demido's own window, without any
   change, is always at /demido/. */
import { Component, createElement, useSyncExternalStore, type ComponentType, type ReactNode } from 'react'
import { files as FILES, parts as PARTS } from 'virtual:demido-parts'

type Ns = Record<string, unknown>
/** A file as a change has it, as the core gives it. */
export interface ChangedFile { path: string; url: string; change: number }
export interface WindowChanges { on: boolean; files: ChangedFile[]; css: string }

/** Demido's own modules, by path ("src/features/files/manager.tsx"), as they loaded. */
const registered = new Map<string, Ns>()
/** Demido's own version of each component drawn through a swap point, by `path#name`. */
const own = new Map<string, ComponentType<never>>()
/** The changed files in use, loaded. `seq` is new each time a file is loaded again, so what it draws starts afresh. */
const changed = new Map<string, { ns: Ns; change: number; url: string; seq: number }>()
/** The changed files the core gives, loaded or not: what `need` loads. */
let wanted = new Map<string, ChangedFile>()
let seq = 0

let version = 0
const heard = new Set<() => void>()
const subscribe = (fn: () => void) => {
  heard.add(fn)
  return () => heard.delete(fn)
}
const now = () => version
function moved() {
  version++
  for (const fn of heard) fn()
}

export function register(path: string, ns: Ns) {
  registered.set(path, ns)
}

/** Called once by each swap point's module, with Demido's own component and the one the module exports. */
export function point(at: string, mine: ComponentType<never>, drawn: { __demido?: string }) {
  own.set(at, mine)
  drawn.__demido = at
}

/** What a component a .tsx file exports draws. */
export function draw(at: string, props: object) {
  return createElement(Swap, { at, props })
}

function Swap({ at, props }: { at: string; props: object }) {
  useSyncExternalStore(subscribe, now)
  const cut = at.lastIndexOf('#')
  const c = changed.get(at.slice(0, cut))
  const name = at.slice(cut + 1)
  const mine = own.get(at) as ComponentType<object>
  const theirs = c?.ns[name] as ComponentType<object> | undefined
  if (!c || !theirs || (typeof theirs !== 'function' && typeof theirs !== 'object')) return createElement(mine, props)
  return createElement(Guard, { key: c.seq, at, change: c.change, theirs, mine, props })
}

interface GuardProps { at: string; change: number; theirs: ComponentType<object>; mine: ComponentType<object>; props: object }
/** A changed part that throws as it is drawn: Demido's own is drawn in its place, and the change is turned off. */
class Guard extends Component<GuardProps, { failed: boolean }> {
  state = { failed: false }
  static getDerivedStateFromError() {
    return { failed: true }
  }
  componentDidCatch(error: unknown) {
    failed(this.props.change, this.props.at, error)
  }
  render(): ReactNode {
    const { theirs, mine, props } = this.props
    return createElement(this.state.failed ? mine : theirs, props)
  }
}

const said = (e: unknown) => (e instanceof Error ? `${e.name}: ${e.message}${e.stack ? `\n${e.stack.split('\n').slice(1, 6).join('\n')}` : ''}` : String(e))

/** Turns a change off in this window, and tells the core why, once. */
const told = new Set<number>()
function failed(change: number, where: string, error: unknown) {
  let gone = false
  for (const [path, c] of changed) if (c.change === change) { changed.delete(path); gone = true }
  for (const [path, f] of wanted) if (f.change === change) wanted.delete(path)
  if (gone) queueMicrotask(moved)
  if (told.has(change)) return
  told.add(change)
  window.dispatchEvent(new CustomEvent('demido:change-failed', { detail: { change, where, error: said(error) } }))
  void fetch(`/api/v1/window/changes/${change}/failed`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ where, error: said(error) }),
  }).catch(() => {})
}

/** What a changed file imports: another changed file, a module of Demido's, or a package the window has. */
async function need(key: string): Promise<Ns> {
  const f = wanted.get(key)
  if (f) return (await import(/* @vite-ignore */ f.url)) as Ns
  const mine = registered.get(key)
  if (mine) return mine
  const load = (PARTS as Record<string, () => Promise<Ns>>)[key]
  if (load) {
    const ns = await load()
    return registered.get(key) ?? ns
  }
  if (key.startsWith('src/')) {
    // A module of Demido's that comes with a part not loaded yet: load those parts, then look again.
    await Promise.all(Object.entries(PARTS as Record<string, () => Promise<Ns>>).filter(([k]) => k.startsWith('src/')).map(([, l]) => l().catch(() => null)))
    const late = registered.get(key)
    if (late) return late
  }
  throw new Error(`${key} is not part of Demido's window.`)
}
;(globalThis as { __demido?: unknown }).__demido = { need }

/** Uses the changes the core gives: loads the files not loaded yet, puts back Demido's own where a file is no longer
    changed, and adds the changes' styles after Demido's own. */
export async function use(changes: WindowChanges) {
  const list = changes.on ? changes.files : []
  wanted = new Map(list.map((f) => [f.path, f]))
  const loaded = await Promise.all(
    list.map(async (f) => {
      const had = changed.get(f.path)
      if (had && had.url === f.url) return { f, c: had }
      try {
        const ns = (await import(/* @vite-ignore */ f.url)) as Ns
        return { f, c: { ns, change: f.change, url: f.url, seq: ++seq } }
      } catch (e) {
        failed(f.change, f.path, e)
        return null
      }
    }),
  )
  const broken = new Set(list.filter((f) => told.has(f.change) && !loaded.some((l) => l?.f === f)).map((f) => f.change))
  changed.clear()
  for (const l of loaded) if (l && !broken.has(l.f.change)) changed.set(l.f.path, l.c)
  let style = document.getElementById('demido-changes')
  if (!style) {
    style = document.createElement('style')
    style.id = 'demido-changes'
  }
  // Last in the page, outside Demido's layers: what a change adds wins over Demido's own.
  style.textContent = changes.on ? changes.css : ''
  document.head.append(style)
  moved()
}

/** Whether this is Demido's own window, which no change touches. */
export const untouched = () => location.pathname.startsWith('/demido/')

async function read(): Promise<WindowChanges | null> {
  try {
    const res = await fetch('/api/v1/window', { headers: { accept: 'application/json' } })
    return res.ok ? ((await res.json()) as WindowChanges) : null
  } catch {
    return null
  }
}

/** Before the window is first drawn: the changes in use, if the core answers soon. */
export async function begin() {
  if (untouched()) return
  const asked = read()
  const first = await Promise.race([asked, new Promise<'late'>((r) => setTimeout(() => r('late'), 2500))])
  if (first === 'late') void asked.then((late) => late && use(late))
  else if (first) await use(first)
}

/** Reads the changes again and uses them (when the core says they changed). */
export async function again() {
  if (untouched()) return
  const c = await read()
  if (c) await use(c)
}

/* Pointing at a part of the window ("Change this"): where the element and the elements around it are written, and the
   components drawing it, nearest first. */
export interface Pointed { at: string[]; parts: string[] }

const where = (mark: string | null) => {
  if (!mark) return null
  const cut = mark.lastIndexOf(':')
  const file = mark.slice(0, cut)
  const path = /^\d+$/.test(file) ? FILES[Number(file)] : file
  return path ? `${path}:${mark.slice(cut + 1)}` : null
}

export function pointed(el: Element): Pointed {
  const at: string[] = []
  for (let e: Element | null = el; e && at.length < 6; e = e.parentElement) {
    const w = where(e.getAttribute('data-d'))
    if (w && !at.includes(w)) at.push(w)
  }
  const parts: string[] = []
  const key = Object.keys(el).find((k) => k.startsWith('__reactFiber$'))
  type Fiber = { return: Fiber | null; type: { __demido?: string } | string | null }
  for (let f = key ? ((el as unknown as Record<string, Fiber>)[key] ?? null) : null; f && parts.length < 8; f = f.return) {
    const t = f.type
    const k = t && typeof t !== 'string' ? t.__demido : undefined
    if (k && !parts.includes(k)) parts.push(k)
  }
  return { at, parts }
}

/** The changes in use, by file: for a part that says it was changed. */
export const changedFiles = () => [...changed.entries()].map(([path, c]) => ({ path, change: c.change }))
