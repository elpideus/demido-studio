/* The files opened here lately, a vault's notes among them, kept by this browser: the last first. Files lists them, and the
   home screen offers the newest to go on with. */
import { create } from 'zustand'
import type { FolderEntry } from '@/data/session-files'

export interface Recent { where: string; entry: Pick<FolderEntry, 'name' | 'path' | 'shown_as'>; at: number }
const KEPT = 'demido.files.recent', MOST = 60
const read = (): Recent[] => { try { const got = JSON.parse(localStorage.getItem(KEPT) ?? '[]') as Recent[]; return Array.isArray(got) ? got.filter((r) => r?.where && r.entry?.path) : [] } catch { return [] } }
export const useRecent = create<{ list: Recent[] }>(() => ({ list: read() }))
const keep = (list: Recent[]) => { useRecent.setState({ list }); try { localStorage.setItem(KEPT, JSON.stringify(list)) } catch { /* only for as long as the window is open, then */ } }
const same = (r: Recent, where: string, path: string) => r.where === where && r.entry.path === path

export const wasOpened = (where: string, e: Recent['entry']) => keep([{ where, entry: { name: e.name, path: e.path, shown_as: e.shown_as }, at: Date.now() }, ...useRecent.getState().list.filter((r) => !same(r, where, e.path))].slice(0, MOST))
export const takeOff = (r: Recent) => keep(useRecent.getState().list.filter((x) => !same(x, r.where, r.entry.path)))
export const emptyRecent = () => keep([])
