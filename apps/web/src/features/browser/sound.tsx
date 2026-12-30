/* Sound (DECISIONS Z34): the person hears their own tabs on the computer Demido runs on, in a set of sign-ins that is theirs
   alone and in their own Private. Everywhere else a tab that plays says once why it is silent, and what can be done. */
import { useState } from 'react'
import { VolumeOff } from 'lucide-react'
import { keepAlone, nameOf, readProfiles, useBrowser } from '@/data/browser'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon } from '@/ui'
import type { Live } from './live'

/** Why nothing is heard of a place: `shared` with sessions; the window is `elsewhere`; or it was opened from elsewhere and is
    to be opened `again`. */
export type SoundHere = 'on' | 'shared' | 'elsewhere' | 'again' | 'none'

const SAID = 'demido.browser.no-sound'
const saidOf = (): string[] => { try { const said = JSON.parse(localStorage.getItem(SAID) ?? '[]'); return Array.isArray(said) ? said : [] } catch { return [] } }

/** One line over the page, the first time something plays there that is not heard. */
export function NoSound({ live, profile }: { live: Live; profile: string | null }) {
  const profiles = useBrowser((s) => s.profiles)
  const [said, setSaid] = useState(saidOf)
  const [asking, setAsking] = useState(false)
  const { sound, tab, owner } = live
  const about = `${sound} ${owner}`
  // What was opened without sound is said each time it is so: it ends with one press.
  const done = () => {
    const now = [...said, about]
    setSaid(now)
    if (sound !== 'again') try { localStorage.setItem(SAID, JSON.stringify(now.filter((s) => !s.startsWith('again ')).slice(-50))) } catch { /* full or off: it is said again next time */ }
  }
  if (asking && profile) return <AloneDialog profile={profile} onClose={(made) => { setAsking(false); if (made) done() }} />
  if (!tab?.plays || sound === 'on' || sound === 'none' || said.includes(about)) return null
  const name = nameOf(profiles, profile ?? 'mine')
  return (
    <p className="br-asks__one"><Icon icon={VolumeOff} size="sm" />
      <span>{sound === 'elsewhere' ? 'This plays without sound: pages are heard only on the computer Demido runs on.'
        : sound === 'again' ? `This plays without sound: it was opened from another computer. ${profile === 'private' ? 'To hear it, Private is emptied and opened again.' : 'To hear it, your tabs are opened again.'}`
        : `This plays without sound: sessions use ${name} too, and what they open is never heard.`}</span>
      {sound === 'shared' && <Button size="sm" onClick={() => setAsking(true)}>Hear it…</Button>}
      {sound === 'again' && <Button size="sm" onClick={() => { done(); live.withSound() }}>{profile === 'private' ? 'Empty and open again' : 'Open again'}</Button>}
      <Button size="sm" variant="ghost" onClick={done}>Got it</Button></p>
  )
}

/** Makes a set of sign-ins the person's alone. */
export function AloneDialog({ profile, onClose }: { profile: string; onClose: (made: boolean) => void }) {
  const { profiles, byDefault } = useBrowser()
  const [busy, setBusy] = useState(false)
  const name = nameOf(profiles, profile)
  // Where the core lets a session go that used it.
  const free = (id: string) => id !== profile && (id === 'private' || profiles?.some((p) => p.id === id && !p.alone))
  const instead = [byDefault, 'mine', 'private'].find(free) ?? 'private'
  const make = async () => {
    setBusy(true)
    try { await keepAlone(profile, true); void readProfiles(); toast(`${name} is yours alone now, and heard on this computer.`, undefined, 'task-done'); onClose(true) } catch (e) { toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed'); setBusy(false) }
  }
  return (
    <Dialog open onOpenChange={(o) => { if (!o) onClose(false) }} title={`Make ${name} yours alone?`}
      text={`Then its tabs are heard on the computer Demido runs on. No session uses ${name} any more: what they have open there is closed, and they use ${instead === 'private' ? 'Private, without your sign-ins,' : nameOf(profiles, instead)} instead. Your own tabs there load again.`}
      actions={<><Button onClick={() => onClose(false)}>Cancel</Button><Button variant="primary" disabled={busy} onClick={() => void make()}>Make it mine alone</Button></>} />
  )
}
