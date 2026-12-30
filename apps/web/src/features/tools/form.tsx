/* Fields made from what a server says it wants (`schema.ts`): one control for each kind, with its words and what is wrong
   with it. The words are the server's, shown as they are. */
import { Select, Switch } from '@/ui'
import type { Field, Filled } from './schema'

function Control({ f, value, wrong, onChange }: { f: Field; value: string; wrong?: string; onChange: (v: string) => void }) {
  const how = { className: 'd-input', value, 'aria-invalid': wrong ? true : undefined, dir: 'auto' as const, onChange: (e: { target: { value: string } }) => onChange(e.target.value) }
  switch (f.kind) {
    case 'one': return <Select label={f.label} value={value} onChange={onChange} options={[...(value === '' || !f.required ? [{ value: '', label: f.required ? 'Choose…' : 'Not said' }] : []), ...f.options!.map((o, i) => ({ value: String(i), label: o.label }))]} />
    case 'long': return <textarea {...how} rows={4} />
    case 'data': return <textarea {...how} className="d-input d-input--mono" rows={3} spellCheck={false} dir="ltr" placeholder={f.list ? '[ ]' : '{ "name": "value" }'} />
    case 'lines': return <textarea {...how} rows={2} spellCheck={f.each === 'text'} placeholder="One a line" />
    case 'number': case 'whole': return <input {...how} type="number" step={f.kind === 'whole' ? 1 : 'any'} min={f.least} max={f.most} />
    default: return <input {...how} type={f.secret ? 'password' : f.input ?? 'text'} autoComplete="off" spellCheck={!f.secret} />
  }
}

export function Fields({ of, filled, wrong = {}, onChange }: { of: Field[]; filled: Filled; wrong?: Record<string, string>; onChange: (filled: Filled) => void }) {
  const set = (f: Field, v: Filled[string]) => onChange({ ...filled, [f.name]: v })
  return (
    <div className="tools__fields">
      {of.map((f) => {
        const label = <span className="d-field__label"><bdi>{f.label}</bdi>{!f.required && f.kind !== 'yes' && <small> · may be left empty</small>}</span>
        const below = <>{f.help && <span className="d-field__help" dir="auto">{f.help}</span>}{wrong[f.name] && <span className="d-field__error" role="alert">{wrong[f.name]}</span>}</>
        if (f.kind === 'yes') return <label key={f.name} className="tools__yes"><Switch label={f.label} checked={filled[f.name] === true} onChange={(on) => set(f, on)} /><span className="d-field">{label}{below}</span></label>
        if (f.kind === 'group') {
          const within = Object.fromEntries(Object.entries(wrong).flatMap(([name, why]) => (name.startsWith(`${f.name}.`) ? [[name.slice(f.name.length + 1), why]] : [])))
          return <fieldset key={f.name} className="d-field tools__group"><legend className="d-field__label"><bdi>{f.label}</bdi>{!f.required && <small> · may be left empty</small>}</legend>{f.help && <span className="d-field__help" dir="auto">{f.help}</span>}<Fields of={f.fields!} filled={filled[f.name] as Filled} wrong={within} onChange={(v) => set(f, v)} /></fieldset>
        }
        if (f.kind === 'several') {
          const chosen = Array.isArray(filled[f.name]) ? (filled[f.name] as string[]) : []
          return (
            <fieldset key={f.name} className="d-field tools__several"><legend className="d-field__label"><bdi>{f.label}</bdi></legend>
              <span className="tools__ticks">{f.options!.map((o, i) => <label key={o.label}><input type="checkbox" className="d-checkbox" checked={chosen.includes(String(i))} onChange={(e) => set(f, e.target.checked ? [...chosen, String(i)] : chosen.filter((c) => c !== String(i)))} /><span>{o.label}</span></label>)}</span>
              {below}
            </fieldset>
          )
        }
        return <label key={f.name} className="d-field">{label}<Control f={f} value={filled[f.name] as string} wrong={wrong[f.name]} onChange={(v) => set(f, v)} />{below}</label>
      })}
    </div>
  )
}
