/* A line for a terminal, with a button that copies it. The button says itself that it did: where a command is shown,
   notices may be covered (the sign-in, a Demido that is away). */
import { useEffect, useState } from 'react'
import { Check, Copy } from 'lucide-react'
import { Button, Icon } from '@/ui'
import { writeClipboard } from '@/ui/clipboard'
import './command.css'

/** `name`: what the button says it copies, for what must not be read out. */
export function Command({ children, name = `“${children}”` }: { children: string; name?: string }) {
  const [said, setSaid] = useState<'copied' | 'refused' | null>(null)
  useEffect(() => {
    if (!said) return
    const t = setTimeout(() => setSaid(null), 2500)
    return () => clearTimeout(t)
  }, [said])
  const copy = () => writeClipboard(children).then(() => setSaid('copied'), () => setSaid('refused'))
  return (
    <span className="cmd">
      <code className="cmd__line" dir="ltr">{children}</code>
      <Button size="sm" variant="ghost" iconOnly aria-label={`Copy ${name}`} onClick={() => void copy()}><Icon icon={said === 'copied' ? Check : Copy} size="sm" /></Button>
      <span className={said === 'refused' ? 'cmd__said' : 'd-visually-hidden'} role="status">{said === 'copied' ? 'Copied' : said === 'refused' ? 'Not copied: select it and copy it yourself' : ''}</span>
    </span>
  )
}
