/* A site's own little picture (DECISIONS Z30): the browser itself fetched it with the page, and Demido keeps it. No site and no
   service is asked for one by this window. Where there is none, a sign of what the thing is. */
import { useState } from 'react'
import { Globe, type LucideIcon } from 'lucide-react'
import { iconUrl } from '@/data/browser'
import { Icon } from '@/ui'

export function SiteIcon({ icon, or = Globe }: { icon: string | null | undefined; or?: LucideIcon }) {
  const [broken, setBroken] = useState<string | null>(null)
  if (!icon || icon === broken) return <Icon icon={or} size="sm" />
  return <img className="br-icon" src={iconUrl(icon)} alt="" width={16} height={16} draggable={false} onError={() => setBroken(icon)} />
}
