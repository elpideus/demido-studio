/* Saved sets of a model's settings (DECISIONS K44): which one the model uses, made, named and deleted beside it; and in a
   session, which one it uses. */
import { useCallback, useEffect, useState } from 'react'
import { ChevronsUpDown, Copy, Ellipsis, Layers, Pencil, Plus, Trash2 } from 'lucide-react'
import { addSet, chooseSessionSet, deleteSet, readSessionSet, readSets, renameSet, useCare, useSet, watchCare, type ModelSets, type SessionSet } from '@/data/model-care'
import { Button, Dialog, Icon, Menu, Select, SettingRow, type MenuEntry } from '@/ui'
import { NameDialog } from './parts'

export interface Sets { now: ModelSets | null; put: (s: ModelSets) => void }
/** A model's sets, read when its page opens and again when any changed. */
export function useSets(id: string): Sets {
  const turn = useCare((s) => s.sets)
  const [now, setNow] = useState<ModelSets | null>(null)
  useEffect(() => {
    let gone = false
    watchCare()
    readSets(id).then((s) => { if (!gone) setNow(s) }, () => {})
    return () => { gone = true }
  }, [id, turn])
  return { now: now?.model === id ? now : null, put: useCallback((s: ModelSets) => setNow(s), []) }
}

type Asked = 'new' | 'copy' | 'name' | 'delete'
/** Which set the model uses, and what can be done with them. */
export function SetsRow({ id, sets }: { id: string; sets: Sets }) {
  const [ask, setAsk] = useState<Asked | null>(null)
  const all = sets.now?.sets ?? [], used = all.find((s) => s.id === sets.now?.chosen) ?? null
  const use = async (which: string | null) => { const now = await useSet(id, which); if (now) sets.put(now) }
  const menu: MenuEntry[] = [
    { label: used ? `Save “${used.name}” as another…` : 'Save as a set…', lead: <Icon icon={Copy} size="sm" />, onSelect: () => setAsk('copy') },
    { label: 'New set, as usual…', lead: <Icon icon={Plus} size="sm" />, disabled: !used, onSelect: () => setAsk('new') },
    { kind: 'sep' },
    { label: 'Rename…', lead: <Icon icon={Pencil} size="sm" />, disabled: !used, onSelect: () => setAsk('name') },
    { label: 'Delete…', lead: <Icon icon={Trash2} size="sm" />, danger: true, disabled: !used, onSelect: () => setAsk('delete') },
  ]
  const make = async (name: string) => {
    const made = await addSet(id, name, ask === 'copy' ? used?.id ?? null : null)
    if (!made) return false
    await use(made.id)
    return true
  }
  return (
    <>
      <SettingRow icon={Layers} label="Saved settings" desc={all.length ? 'Which of them it answers with. A session can use another.' : 'Keep several, each with a name: one for code, one for stories.'}>
        {all.length > 0
          ? <><Select label="Saved settings" value={used?.id ?? ''} onChange={(v) => void use(v || null)} options={[{ value: '', label: 'As usual' }, ...all.map((s) => ({ value: s.id, label: s.name }))]} />
              <Menu align="end" items={menu} trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for saved settings"><Icon icon={Ellipsis} size="sm" /></Button>} /></>
          : <Button size="sm" disabled={!sets.now} onClick={() => setAsk('new')}>Save a set…</Button>}
      </SettingRow>
      {(ask === 'new' || ask === 'copy') && <NameDialog title="Save a set of settings" text={`It begins as ${ask === 'copy' && used ? `“${used.name}”` : 'its usual settings are'}, and is used from its next answer. Change it with “Change…”.`} label="Name" placeholder="Exact" go="Save" onGo={make} onClose={() => setAsk(null)} />}
      {ask === 'name' && used && <NameDialog title="Rename the set" label="Name" value={used.name} go="Rename" onGo={async (name) => Boolean(await renameSet(id, used.id, name))} onClose={() => setAsk(null)} />}
      {ask === 'delete' && used && (
        <Dialog open onOpenChange={(o) => !o && setAsk(null)} title={`Delete “${used.name}”?`} text="Sessions that use it go on with the model’s usual settings. It cannot be undone."
          actions={<><Button onClick={() => setAsk(null)}>Keep it</Button><Button variant="danger" onClick={() => { setAsk(null); void deleteSet(id, used.id).then((now) => { if (now) sets.put(now) }) }}>Delete</Button></>} />
      )}
    </>
  )
}

/** In a session, beside its model: which of the model's sets it is answered with. Nothing where the model has none. */
export function SessionSetField({ session, model }: { session: string; model: string }) {
  const turn = useCare((s) => s.sets)
  const [now, setNow] = useState<SessionSet | null>(null)
  useEffect(() => {
    let gone = false
    watchCare()
    readSessionSet(session).then((s) => { if (!gone) setNow(s) }, () => { if (!gone) setNow(null) })
    return () => { gone = true }
  }, [session, model, turn])
  if (!now?.sets.length || now.model !== model) return null
  const name = (id: string | null) => now.sets.find((s) => s.id === id)?.name ?? 'As usual'
  const choose = (which: string | null) => async () => { const got = await chooseSessionSet(session, which); if (got) setNow(got) }
  const items: MenuEntry[] = [
    { label: 'As the model is set', hint: name(now.of_model), checked: now.chosen === null, onSelect: choose(null) },
    { kind: 'sep' },
    { label: 'As usual', checked: now.chosen === 'usual', onSelect: choose('usual') },
    ...now.sets.map((s): MenuEntry => ({ label: s.name, checked: now.chosen === s.id, onSelect: choose(s.id) })),
  ]
  return (
    <div className="sess-field"><span>Settings</span>
      <Menu align="end" items={items} trigger={<button type="button" className="sess-pick" aria-label={`Settings: ${name(now.in_use)}`} title={name(now.in_use)}><span className="sess-pick__name">{name(now.in_use)}</span><Icon icon={ChevronsUpDown} size="sm" /></button>} />
    </div>
  )
}
