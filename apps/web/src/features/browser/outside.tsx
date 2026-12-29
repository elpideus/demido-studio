/* The question before a server's page is opened in the person's own browser (`data/outside.ts`). */
import { useNavigate } from 'react-router'
import { coreGet, coreSend } from '@/data/core'
import { answerOutside, useOutside } from '@/data/outside'
import { PERSON } from '@/data/browser'
import { toast } from '@/data/toasts'
import { Button, Dialog } from '@/ui'

/** Opens an address in Demido's browser, among a session's tabs or the person's own. */
export async function inDemidosBrowser(address: string, navigate: (to: string) => void, session?: string) {
  try {
    const place = session ?? `${PERSON}${(await coreGet<{ default: string }>('/browser/profiles')).default}`
    await coreSend('POST', `/browser/places/${encodeURIComponent(place)}/tabs`, { address })
    navigate(`/browser?place=${encodeURIComponent(place)}`)
  } catch (e) { toast(`Not opened. ${(e as Error).message}`, undefined, 'task-failed') }
}

export function OutsideQuestion() {
  const asked = useOutside((s) => s.asked)
  const navigate = useNavigate()
  if (!asked) return null
  return (
    <Dialog open onOpenChange={(o) => !o && answerOutside(false)} title="Open it in your own browser?"
      text="A model started this server, and it can read everything in the session's folder. In your own browser its page can send that anywhere. In Demido's browser it loads nothing from elsewhere until you say so."
      actions={<>
        <Button onClick={() => answerOutside(true)}>In my own browser</Button>
        <Button variant="primary" onClick={() => { const at = answerOutside(false); if (at) void inDemidosBrowser(at, navigate) }}>In Demido's browser</Button>
      </>} />
  )
}
