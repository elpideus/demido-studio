/* Apps (DECISIONS I14 to I16): windows a model makes when the person asks, or the person adds from a file, kept by the
   core. Each runs in a frame of no origin of its own and asks Demido for what it was granted (`features/apps/frame`). */
import { create } from 'zustand'
import {
  AppWindow, Bell, Bike, Bot, BookOpen, Brain, Briefcase, Calculator, Calendar, CalendarCheck, Camera, Car, ChartBar, ChartLine, ChartPie, Clock, AlarmClock, Cloud, CloudSun, Code,
  Coffee, Compass, Database, Dices, Dumbbell, FileText, Flag, Flower2, Folder, Gamepad2, Globe, GraduationCap, Heart, House, Image, Kanban, Languages, LayoutDashboard, LayoutGrid, Leaf,
  Lightbulb, List, ListTodo, Mail, Map, MapPin, MessageSquare, Moon, Music, Newspaper, Notebook, NotebookPen, Palette, PenTool, PiggyBank, Plane, Puzzle, Receipt, Rocket, ShoppingCart,
  Sparkles, SquareCheck, Star, Sun, Table, Target, Terminal, Timer, Trophy, Users, Utensils, Wallet, type LucideIcon,
} from 'lucide-react'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { useLocal } from './local-models'
import { chosenModels, useProviders } from './providers'
import { useSettings } from './settings'
import type { Audit } from '@/desktop/audit'

export interface AppSummary {
  id: string; name: string; description: string; icon: string; version: number; versions: number
  needs: string[]; granted: string[]; in_dock: boolean; from: string; width: number | null; height: number | null; added_at: number; changed_at: number
}
export interface Need { need: string; said: string }
export interface Checked { app: Record<string, unknown>; needs: Need[]; review: Audit; taken: boolean }
export interface Version { n: number; name: string; needs: string[]; size: number }

/** The icons an app may have, by the names the core accepts (`apps::ICONS`). */
export const ICONS: Record<string, LucideIcon> = {
  'app-window': AppWindow, 'layout-grid': LayoutGrid, 'layout-dashboard': LayoutDashboard, calendar: Calendar, 'calendar-check': CalendarCheck, 'square-check': SquareCheck,
  'list-todo': ListTodo, list: List, notebook: Notebook, 'notebook-pen': NotebookPen, 'book-open': BookOpen, calculator: Calculator, timer: Timer, clock: Clock, 'alarm-clock': AlarmClock,
  'chart-line': ChartLine, 'chart-bar': ChartBar, 'chart-pie': ChartPie, music: Music, image: Image, camera: Camera, map: Map, 'map-pin': MapPin, globe: Globe, compass: Compass,
  'gamepad-2': Gamepad2, 'dice-5': Dices, puzzle: Puzzle, heart: Heart, star: Star, sparkles: Sparkles, wallet: Wallet, 'piggy-bank': PiggyBank, 'shopping-cart': ShoppingCart,
  receipt: Receipt, cloud: Cloud, 'cloud-sun': CloudSun, sun: Sun, moon: Moon, leaf: Leaf, 'flower-2': Flower2, dumbbell: Dumbbell, utensils: Utensils, coffee: Coffee, plane: Plane,
  car: Car, bike: Bike, 'message-square': MessageSquare, mail: Mail, terminal: Terminal, code: Code, database: Database, folder: Folder, 'file-text': FileText, 'pen-tool': PenTool,
  palette: Palette, brain: Brain, bot: Bot, rocket: Rocket, trophy: Trophy, flag: Flag, bell: Bell, 'graduation-cap': GraduationCap, briefcase: Briefcase, house: House, users: Users,
  kanban: Kanban, table: Table, languages: Languages, newspaper: Newspaper, lightbulb: Lightbulb, target: Target,
}
export const iconOf = (name: string): LucideIcon => ICONS[name] ?? AppWindow

/** What each need means, as the core says it (`apps::said`), for an app already kept. */
export function said(need: string): string {
  if (need.startsWith('network:')) return `Reach ${need.slice(8)}, through Demido`
  return ({
    storage: 'Keep data of its own in Demido',
    models: 'Ask your models questions (a model at a provider costs money)',
    sessions: 'See the titles of your sessions, open one, or start one with words in its message box',
    notify: "Show notices in Demido's window",
  } as Record<string, string>)[need] ?? need
}

export const useApps = create<{ list: AppSummary[] | null; failed: boolean }>(() => ({ list: null, failed: false }))

export async function readApps() {
  try { useApps.setState({ list: await coreGet<AppSummary[]>('/apps'), failed: false }) } catch { useApps.setState({ failed: true }) }
}

let heard = false
/** Reads them once, and again whenever one is added, changed or removed (by a model, or another window). */
export function watchApps() {
  if (heard) return
  heard = true
  void readApps()
  onMissed(() => void readApps())
  for (const kind of ['app.added', 'app.changed', 'app.removed']) onCoreEvent(kind, () => void readApps())
}

/** The model an app asks: Settings' choice, else the one new sessions start with (a model on this computer first). */
export function modelForApps(): string | undefined {
  const chosen = String(useSettings.getState().core['apps.model']?.value ?? '').trim()
  if (chosen) return chosen
  return useLocal.getState().list?.models[0]?.id ?? chosenModels(useProviders.getState().providers)[0]?.id
}

export const checkApp = (app: unknown) => coreSend<Checked>('POST', '/apps/check', { app })
export const reviewApp = (app: unknown, model: string) => coreSend<Audit>('POST', '/apps/review', { app, model })
export const addApp = (app: unknown, granted: string[]) => coreSend<AppSummary>('POST', '/apps', { app, granted })
export const changeApp = (id: string, change: { granted?: string[]; in_dock?: boolean }) => coreSend<AppSummary>('PATCH', `/apps/${encodeURIComponent(id)}`, change)
export const removeApp = (id: string) => coreSend<AppSummary>('DELETE', `/apps/${encodeURIComponent(id)}`)
export const versionsOf = (id: string) => coreGet<Version[]>(`/apps/${encodeURIComponent(id)}/versions`)
export const toVersion = (id: string, n: number) => coreSend<AppSummary>('POST', `/apps/${encodeURIComponent(id)}/versions/${n}`)
export const appFile = (id: string) => coreGet<Record<string, unknown>>(`/apps/${encodeURIComponent(id)}`)
