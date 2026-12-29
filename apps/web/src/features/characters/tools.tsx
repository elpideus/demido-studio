/* Which tools a character's model may use (DECISIONS E11): all that the settings allow, or only some kinds of them, as the
   Tools screen names them. Never more than the settings allow. */
import { useNavigate } from 'react-router'
import { PackagePlus, Wrench } from 'lucide-react'
import { useSettings } from '@/data/settings'
import { BUILT_IN } from '@/features/tools/built-in'
import { Icon, SettingRow, Switch } from '@/ui'

const ADDED = { id: 'added', name: 'Tools you added', icon: PackagePlus }
const KINDS = [...BUILT_IN, ADDED].map(({ id, name, icon }) => ({ id, name, icon }))

export function ItsTools({ value, onChange }: { value: string[] | null; onChange: (tools: string[] | null) => void }) {
  const navigate = useNavigate()
  const settings = useSettings((s) => s.core)
  const off = (id: string) => BUILT_IN.find((g) => g.id === id)?.off?.((key) => settings[key]?.value) ?? false
  return (
    <div className="d-settings">
      <SettingRow icon={Wrench} label="Every tool your settings allow" desc={value ? `${value.length || 'None'} of ${KINDS.length} kinds. What you show it, it can always read.` : 'Turn it off to choose which.'}>
        <Switch label="Every tool your settings allow" checked={!value} onChange={(all) => onChange(all ? null : KINDS.map((k) => k.id))} />
      </SettingRow>
      {value && (
        <ul className="chr-tools" aria-label="Kinds of tools it may use">
          {KINDS.map((k) => (
            <li key={k.id}>
              <Icon icon={k.icon} size="sm" />
              <span>{k.name}{off(k.id) && <> · <button type="button" className="chr-link" aria-label={`${k.name}: off for all. See it in Tools`} onClick={() => navigate(`/tools/built-in/${k.id}`)}>off for all</button></>}</span>
              <Switch label={k.name} checked={value.includes(k.id)} onChange={(on) => onChange(KINDS.map((x) => x.id).filter((id) => (id === k.id ? on : value.includes(id))))} />
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
