/* The models of a provider: those sessions may use, and choosing them. Nothing is sent to a model that is not chosen here. */
import { useEffect, useMemo, useState } from 'react'
import { useNavigate } from 'react-router'
import { Brain, Copy, Eye, Gift, MessageSquarePlus, RefreshCw, Unlink } from 'lucide-react'
import { choose, holds, listModels, priceOf, useProviders, type ProviderView, type RemoteModel } from '@/data/providers'
import { newSession } from '@/data/real-sessions'
import { Button, ContextMenu, Dialog, Icon, Signal, Skeleton, Switch, Tip } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { Find, Some, type Filter } from '@/ui/list'

/** How a model thinks, in a few words. */
export function thinks(m: RemoteModel): string {
  if (!m.thinking.length) return m.provider === 'opencode' ? 'thinks as OpenCode sets it' : 'does not think first'
  const levels = m.thinking.join(', ')
  return m.always_thinks ? `always thinks first (${levels})` : m.thinking[0] === 'on' ? 'can think first' : `can think first: ${levels}`
}
const price = (m: RemoteModel) => { const p = priceOf(m); return p === 'free' ? null : p.replace(', a million tokens', '') }

type Want = 'free' | 'thinks' | 'sees'
const WANTS: { id: Want; label: string; icon: typeof Eye; is: (m: RemoteModel) => boolean }[] = [
  { id: 'free', label: 'Free', icon: Gift, is: (m) => m.free },
  { id: 'thinks', label: 'Think first', icon: Brain, is: (m) => m.thinking.length > 0 },
  { id: 'sees', label: 'See pictures', icon: Eye, is: (m) => m.takes.some((t) => t === 'images') },
]

export function ModelsDialog({ p, onClose }: { p: ProviderView; onClose: () => void }) {
  const [list, setList] = useState<RemoteModel[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [find, setFind] = useState('')
  const [wants, setWants] = useState<Want[]>([])
  const [turn, setTurn] = useState(0)
  const chosen = useProviders((s) => s.providers?.find((x) => x.id === p.id)?.chosen ?? [])
  useEffect(() => {
    let alive = true
    setList(null)
    setError(null)
    listModels(p.id, turn > 0).then((l) => { if (alive) setList(l) }, (e: Error) => { if (alive) setError(e.message) })
    return () => { alive = false }
  }, [p.id, turn])
  const shown = useMemo(() => {
    const words = find.toLocaleLowerCase().split(/\s+/).filter(Boolean)
    return (list ?? []).filter((m) => wants.every((w) => WANTS.find((x) => x.id === w)!.is(m)) && words.every((w) => `${m.name} ${m.id}`.toLocaleLowerCase().includes(w)))
  }, [list, find, wants])
  const filters: Filter[] = WANTS.map((w) => ({ id: w.id, label: w.label, icon: w.icon, on: wants.includes(w.id), toggle: () => setWants((was) => (was.includes(w.id) ? was.filter((x) => x !== w.id) : [...was, w.id])) }))
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`Models of ${p.name}`}
      text={p.kind === 'program' ? `Those turned on can be used in sessions. ${p.name} runs them with its own tools.` : 'Those turned on can be used in sessions, and nothing is sent to the others. Prices are for a million tokens.'}
      actions={<Button variant="primary" onClick={onClose}>Done</Button>}>
      <div className="prov-choose">
        <div className="prov-choose__find">
          <Find main={false} value={find} onChange={setFind} label={`Search the models of ${p.name}`} placeholder="Search" filters={filters} onClear={() => setWants([])} />
          <Tip label={`Ask ${p.name} again`}><Button size="sm" variant="ghost" iconOnly aria-label="Ask again" onClick={() => setTurn((n) => n + 1)}><Icon icon={RefreshCw} size="sm" /></Button></Tip>
        </div>
        {!list && !error && <Skeleton rows={5} />}
        {error && <Signal level="caution" actions={<Button size="sm" onClick={() => setTurn((n) => n + 1)}>Try again</Button>}>{p.name} did not say which models it has. {error}</Signal>}
        {list && (
          <ul className="prov-models">
            <Some of={shown} first={60}>{(m) => {
              const on = chosen.some((c) => c.id === m.id)
              return (
                <li key={m.id}>
                  <label>
                    <span className="prov-model__text">
                      <span><b title={m.id}>{m.name}</b>{m.free && <span className="d-badge">Free</span>}</span>
                      <small>{[price(m), m.context_length ? `holds ${holds(m.context_length)}` : null, thinks(m)].filter(Boolean).join(' · ')}</small>
                      {m.price_from === 'highest' && <small>Its price is not known here: it is counted at the highest of {p.name}.</small>}
                      {m.note && <small>{m.note}</small>}
                    </span>
                    <Switch label={m.name} checked={on} onChange={(v) => void choose(p.id, m.id, v)} />
                  </label>
                </li>
              )
            }}</Some>
            {!shown.length && <li className="prov-note">None that match.</li>}
          </ul>
        )}
      </div>
    </Dialog>
  )
}

/** The chosen models of a provider, each to use or to let go. */
export function Chosen({ p }: { p: ProviderView }) {
  const go = useNavigate()
  const start = async (id: string) => { const made = await newSession(id); if (made) go(`/sessions/${made}`) }
  return (
    <ul className="d-settings prov-models">
      {p.chosen.map((m) => (
        <ContextMenu key={m.id} items={[
          { label: 'New session with it', lead: <Icon icon={MessageSquarePlus} size="sm" />, onSelect: () => void start(m.id) },
          { label: 'Copy the name', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(m.id.slice(p.id.length + 1)) },
          { kind: 'sep' },
          { label: 'Let go of it', hint: 'sessions keep their messages', lead: <Icon icon={Unlink} size="sm" />, onSelect: () => void choose(p.id, m.id, false) },
        ]}>
          <li>
            <span className="prov-model__text">
              <span><b title={m.id}>{m.name}</b>{m.free && <span className="d-badge">Free</span>}</span>
              <small>{p.kind === 'program' ? m.note ?? priceOf(m) : [price(m), m.context_length ? `holds ${holds(m.context_length)}` : null, thinks(m)].filter(Boolean).join(' · ')}</small>
            </span>
            <Tip label="Sessions can no longer use it. Those that do keep their messages."><Button size="sm" variant="ghost" onClick={() => void choose(p.id, m.id, false)}>Let go</Button></Tip>
            <Button size="sm" variant="ghost" onClick={() => void start(m.id)}>New session</Button>
          </li>
        </ContextMenu>
      ))}
    </ul>
  )
}
