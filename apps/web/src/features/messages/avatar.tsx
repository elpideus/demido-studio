import { UserRound, UsersRound } from 'lucide-react'
import { Icon, cx } from '@/ui'

/** The face of one without a picture: a colour from the name, with its initials. */
export function Avatar({ name, group, size }: { name: string; group?: boolean; size?: 'xl' }) {
  let hue = 0
  for (const ch of name) hue = (hue * 31 + ch.charCodeAt(0)) % 360
  const letters = name.replace(/^[^A-Za-z]+/, '').split(/[\s-]+/).slice(0, 2).map((w) => w.charAt(0)).join('').toUpperCase()
  return (
    <span className={cx('d-avatar', 'msgs__avatar', size && `msgs__avatar--${size}`)} style={{ background: `oklch(0.56 0.1 ${hue})` }} aria-hidden="true">
      {group && !name.startsWith('#') ? <Icon icon={UsersRound} size={size === 'xl' ? 'xl' : 'sm'} /> : name.startsWith('#') ? '#' : letters || <Icon icon={UserRound} size={size === 'xl' ? 'xl' : 'sm'} />}
    </span>
  )
}
