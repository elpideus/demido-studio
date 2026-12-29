/* The field a password is typed in: it can be shown, it says when Caps Lock is on, and password managers know it. */
import { useId, useRef, useState, type KeyboardEvent } from 'react'
import { Eye, EyeOff } from 'lucide-react'
import { Button, cx, Icon } from '@/ui'

export function PasswordField({ label, value, onChange, kind, help, wrong, large, first, sending, disabled }: {
  label: string
  value: string
  onChange: (v: string) => void
  /** Whether it is the one kept already, or one being chosen: a password manager fills the first and offers one for the second. */
  kind: 'current-password' | 'new-password'
  help?: string
  /** The id of what says that it was refused. */
  wrong?: string
  large?: boolean
  /** The keyboard starts here. */
  first?: boolean
  /** It is being sent: hidden again, so that no browser keeps it as an ordinary word that was typed. */
  sending?: boolean
  disabled?: boolean
}) {
  const id = useId()
  const box = useRef<HTMLInputElement>(null)
  const [shown, setShown] = useState(false)
  const [caps, setCaps] = useState(false)
  const look = (e: KeyboardEvent) => setCaps(e.getModifierState('CapsLock'))
  return (
    <div className="d-field">
      <label className="d-field__label" htmlFor={id}>{label}</label>
      <span className="d-input-wrap">
        <input ref={box} id={id} className={cx('d-input', large && 'd-input--lg')} type={shown && !sending ? 'text' : 'password'} name="password" autoComplete={kind} autoCapitalize="none" autoCorrect="off" spellCheck={false}
          value={value} disabled={disabled} data-first={first ? '' : undefined} aria-invalid={wrong ? true : undefined} aria-describedby={cx(`${id}-caps`, help && `${id}-help`, wrong)}
          onChange={(e) => onChange(e.target.value)} onKeyDown={look} onKeyUp={look} onBlur={() => setCaps(false)} />
        <Button size="sm" variant="ghost" iconOnly pressed={shown} disabled={disabled} aria-label="Show the password" onClick={() => { setShown(!shown); box.current?.focus() }}><Icon icon={shown ? EyeOff : Eye} size="sm" /></Button>
      </span>
      <span id={`${id}-caps`} className="sin-caps" role="status">{caps ? 'Caps Lock is on.' : ''}</span>
      {help && <span id={`${id}-help`} className="d-field__help">{help}</span>}
    </div>
  )
}
