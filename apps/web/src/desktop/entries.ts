/* The apps as the dock and the launcher have them, and which of them a window is of. */
import { allFeatures, GROUPS, type Feature } from '@/app/registry'
import { iconOf, useApps } from '@/data/apps'
import { useViews, type Win } from './store'

export const featureOf = (id: string) => allFeatures().find((f) => f.id === id)

/** Where a window's app sits in the dock: a feature, or one of its own entries (WhatsApp, Telegram, Discord). */
export interface Entry { key: string; title: string; icon: Feature['icon']; path: string; app: string; dock?: boolean }
export function entries(): Entry[] {
  const own = GROUPS.flatMap((g) => allFeatures().filter((f) => f.group === g)).flatMap((f) =>
    (f.nav ?? [{ title: f.title, icon: f.icon, path: f.path }]).map((n) => ({ key: n.path, title: n.title, icon: n.icon, path: `/${n.path}`, app: f.id })),
  )
  // The apps a model made or the person added (DECISIONS I14), each with its own icon, after the Apps window.
  const apps = (useApps.getState().list ?? []).map((a) => ({ key: `apps/${a.id}`, title: a.name, icon: iconOf(a.icon), path: `/apps/${encodeURIComponent(a.id)}`, app: 'apps', dock: a.in_dock }))
  const at = own.findIndex((e) => e.app === 'apps')
  return at < 0 ? [...own, ...apps] : [...own.slice(0, at + 1), ...apps, ...own.slice(at + 1)]
}
/** The dock entry a window belongs to: the longest entry path its own path starts with; for what is shown from an app, that app's. */
export const entryOf = (win: Win, all: Entry[]) => win.view ? all.find((e) => e.key === win.view!.of) : all.filter((e) => e.app === win.app && (win.path === `/${e.key}` || win.path.startsWith(`/${e.key}/`) || !featureOf(e.app)?.nav)).sort((a, b) => b.key.length - a.key.length)[0]

/** What a window is called: its screen, and for a session the session's own title. */
export function titleOf(win: Win, sessions: { id: string; title: string }[] | null): string {
  if (win.view) return useViews.getState()[win.id]?.title ?? 'Demido'
  if (win.app === 'sessions') {
    const id = win.path.split('/')[2]
    const s = id ? sessions?.find((x) => x.id === id) : undefined
    if (s) return s.title
  }
  return entryOf(win, entries())?.title ?? featureOf(win.app)?.title ?? 'Demido'
}
