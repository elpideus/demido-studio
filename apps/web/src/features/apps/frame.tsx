/* An app, running (DECISIONS I14 to I16): its page in a frame of no origin of its own (the core serves it under the
   app's policy, Demido's bridge first), and what it asks of Demido answered here. Every message from the frame is
   checked to come from it, and against what the person granted; the core checks again what reaches it. Demido's
   colours go to the page as CSS variables of Demido's own names, at once and whenever they change. */
import { useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { coreGet, coreSend } from '@/data/core'
import { modelForApps, type AppSummary } from '@/data/apps'
import { newSession, useReal } from '@/data/real-sessions'
import { useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { useLook } from '@/desktop/themes'
import { insert } from '@/features/sessions/draft'
import { firstModel } from '@/data/model-choices'
import { Button, Signal } from '@/ui'
import { DESKTOPS, pressedIn } from '@/ui/keys'
import { Asking } from './ask'

/** Demido's own tokens an app is given, so that it can look as Demido does. */
const TOKENS = [
  '--d-color-bg-canvas', '--d-color-bg-sunken', '--d-color-bg-surface', '--d-color-bg-raised', '--d-color-text-primary', '--d-color-text-secondary', '--d-color-text-tertiary',
  '--d-color-accent-base', '--d-color-accent-hover', '--d-color-accent-on', '--d-color-border-default', '--d-color-border-hairline', '--d-color-fill-control', '--d-color-fill-hover',
  '--d-color-fill-selected', '--d-color-success-base', '--d-color-caution-base', '--d-color-danger-base', '--d-radius-sm', '--d-radius-md', '--d-radius-lg', '--d-font-family-sans',
  '--d-font-family-mono', '--d-type-body-size', '--d-type-caption-size',
]

function lookOf(doc: Document) {
  const style = getComputedStyle(doc.documentElement)
  const tokens: Record<string, string> = {}
  for (const t of TOKENS) {
    const v = style.getPropertyValue(t).trim()
    if (v) tokens[t] = v
  }
  const chosen = doc.documentElement.dataset.theme
  const mode = chosen === 'light' || chosen === 'dark' ? chosen : doc.defaultView?.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark'
  return { tokens, mode }
}

const enc = encodeURIComponent

/** How much of one kind an app may have under way at once, and how much may wait for its turn. A browser has room for so many
    requests and no more, and Demido's own window takes them from the same place: an app that asked without end would leave it
    none. What waits is still done when the app is closed: it may be what the person just wrote. */
const AT_ONCE = 6, MOST_WAITING = 1000
function turns() {
  const kinds = new Map<string, { going: number; waiting: (() => void)[] }>()
  return async <T,>(kind: string, full: string, act: () => Promise<T> | T): Promise<T> => {
    const k = kinds.get(kind) ?? { going: 0, waiting: [] }
    kinds.set(kind, k)
    if (k.going < AT_ONCE) k.going++
    else if (k.waiting.length >= MOST_WAITING) throw new Error(full)
    else await new Promise<void>((go) => k.waiting.push(go))
    // The next one takes this one's place, so that none that comes in between goes before it.
    try { return await act() } finally { const next = k.waiting.shift(); if (next) next(); else k.going-- }
  }
}

/** What an app writes under one key: one at a time, so that the newest is the one that stays, and of those that wait only the
    newest is written, for all of them. */
function newest() {
  type Key = { going: Promise<unknown>; next?: () => Promise<unknown>; then?: Promise<unknown> }
  const keys = new Map<string, Key>()
  const begin = (key: string, act: () => Promise<unknown>) => {
    const k: Key = { going: act() }
    keys.set(key, k)
    const end = () => { if (!k.next) keys.delete(key) }
    k.going.then(end, end)
    return k.going
  }
  return (key: string, act: () => Promise<unknown>) => {
    const k = keys.get(key)
    if (!k) return begin(key, act)
    k.next = act
    return k.then ??= k.going.catch(() => {}).then(() => begin(key, k.next!))
  }
}

export function AppFrame({ app }: { app: AppSummary }) {
  const frame = useRef<HTMLIFrameElement>(null)
  const navigate = useNavigate()
  // Whatever changes Demido's look is sent on to the page.
  const theme = useLook((s) => s.theme.id)
  const mode = useSetting<string>('appearance.theme', 'system')
  const accent = useSetting<string>('appearance.accent', 'auto')
  // What the page said last of what does not work in it, and of which version: another one may be well.
  const src = `/api/v1/apps/${enc(app.id)}/page?v=${app.version}&g=${app.granted.length}`
  const [fault, setFault] = useState<{ of: string; text: string } | null>(null)
  const [mending, setMending] = useState(false)
  const now = useRef(src)
  now.current = src
  const own = useRef(app)
  own.current = app

  useEffect(() => {
    const el = frame.current
    const win = el?.ownerDocument.defaultView
    if (!el || !win) return
    const inTurn = turns(), inOrder = newest()
    // One press of the person's is good for one session opened or started, also when the app has to ask a model first: an
    // app that does it by itself could fill the list with them, and take the window from under the person's hands.
    let pressed = false
    const onePress = () => {
      if (!pressed) throw new Error('An app opens or starts a session only once you pressed something in it.')
      pressed = false
    }
    const onMessage = async (e: MessageEvent) => {
      if (e.source !== el.contentWindow) return
      const d = e.data as { demido?: number; id?: number; method?: string; params?: Record<string, unknown>; key?: unknown; fault?: unknown } | null
      if (!d || d.demido !== 1) return
      if (d.key) return pressedIn(el, d.key)
      if (typeof d.fault === 'string') return setFault({ of: now.current, text: d.fault.slice(0, 300) })
      if (win.navigator.userActivation?.isActive !== false) pressed = true
      if (typeof d.method !== 'string') return
      const a = own.current
      const reply = (result?: unknown, error?: string) => el.contentWindow?.postMessage({ demido: 1, id: d.id, result, error }, '*')
      const p = d.params ?? {}
      const need = (n: string) => {
        if (!a.granted.includes(n)) throw new Error(`You did not let ${a.name} ${n === 'storage' ? 'keep data' : n === 'models' ? 'ask your models' : n === 'sessions' ? 'see your sessions' : n === 'notify' ? 'show notices' : `reach ${n}`}.`)
      }
      const act = async () => {
        switch (d.method) {
          case 'hello':
            return { granted: a.granted, app: { id: a.id, name: a.name, version: a.version }, look: lookOf(el.ownerDocument), keys: DESKTOPS }
          case 'storage.get': need('storage'); return await coreGet(`/apps/${enc(a.id)}/data/${enc(String(p.key ?? ''))}`)
          case 'storage.set': need('storage'); return await coreSend('PUT', `/apps/${enc(a.id)}/data/${enc(String(p.key ?? ''))}`, { value: p.value ?? null })
          case 'storage.remove': need('storage'); return await coreSend('DELETE', `/apps/${enc(a.id)}/data/${enc(String(p.key ?? ''))}`)
          case 'storage.keys': need('storage'); return await coreGet(`/apps/${enc(a.id)}/data`)
          case 'models.ask': {
            need('models')
            const model = modelForApps()
            if (!model) throw new Error('There is no model to ask: get one in Models, or in Providers choose one or add a server of your own.')
            return await coreSend('POST', `/apps/${enc(a.id)}/ask`, { prompt: String(p.prompt ?? ''), system: typeof p.system === 'string' ? p.system : undefined, model })
          }
          case 'sessions.list':
            need('sessions')
            return (useReal.getState().list ?? []).map((s) => ({ id: s.id, title: s.title }))
          case 'sessions.open':
            need('sessions'); onePress()
            navigate(`/sessions/${enc(String(p.id ?? ''))}`)
            return true
          case 'sessions.start': {
            need('sessions'); onePress()
            // The words wait in the new session's message box: the person sends them, or not.
            const id = await newSession(firstModel())
            if (!id) throw new Error('No session was started.')
            if (typeof p.text === 'string' && p.text.trim()) insert(id, p.text.slice(0, 20_000))
            navigate(`/sessions/${enc(id)}`)
            return id
          }
          case 'notify.show':
            need('notify')
            toast(`${a.name}: ${String(p.text ?? '').slice(0, 300)}`)
            return true
          case 'network.fetch': {
            let host = ''
            try { host = new URL(String(p.url ?? '')).host } catch { throw new Error('That is not an address.') }
            need(`network:${host}`)
            const headers = p.headers && typeof p.headers === 'object' ? Object.fromEntries(Object.entries(p.headers as Record<string, unknown>).map(([k, v]) => [k, String(v)])) : {}
            const body = p.body === undefined || p.body === null ? undefined : typeof p.body === 'string' ? p.body : JSON.stringify(p.body)
            return await coreSend('POST', `/apps/${enc(a.id)}/fetch`, { url: p.url, method: p.method ?? 'GET', headers, body })
          }
          default:
            throw new Error(`Demido has no "${d.method}".`)
        }
      }
      try {
        const method = d.method, run = () => inTurn(method.split('.')[0], `${a.name} asks for too much at once.`, act)
        reply(await (method === 'storage.set' || method === 'storage.remove' ? inOrder(String(p.key ?? ''), run) : run()))
      } catch (err) {
        reply(undefined, (err as Error).message)
      }
    }
    win.addEventListener('message', onMessage)
    return () => win.removeEventListener('message', onMessage)
  }, [navigate])

  // Demido's look, again, when it changes.
  useEffect(() => {
    const el = frame.current
    if (!el) return
    const send = () => el.contentWindow?.postMessage({ demido: 1, look: lookOf(el.ownerDocument) }, '*')
    send()
    const media = el.ownerDocument.defaultView?.matchMedia('(prefers-color-scheme: light)')
    media?.addEventListener('change', send)
    return () => media?.removeEventListener('change', send)
  }, [theme, mode, accent])

  const broken = fault?.of === src ? fault.text : null
  return (
    <div className="appf-in">
      <iframe ref={frame} className="appf" title={app.name} sandbox="allow-scripts allow-forms" src={src} />
      {broken !== null && (
        <Signal level="caution" actions={<><Button size="sm" onClick={() => setMending(true)}>Mend it…</Button><Button size="sm" variant="ghost" onClick={() => setFault(null)}>Hide</Button></>}>
          Something in {app.name} does not work. It says: “<bdi>{broken}</bdi>”
        </Signal>
      )}
      {mending && <Asking app={app} begin={`Something in ${app.name} does not work. As it runs, it says: “${broken ?? fault?.text ?? ''}”. Find out why, and mend it.`} onClose={() => setMending(false)} />}
    </div>
  )
}
