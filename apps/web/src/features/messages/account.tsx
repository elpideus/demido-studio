/* The person's own profile and privacy at the service, as its own settings show them (DECISIONS G31): their
   picture, name and about text; who sees their last seen, picture, about text and number, who may add them to
   groups or call them, and read receipts. Each change is made at the service, for all the person's devices. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Camera, Trash2 } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Dialog, Glyph, Icon, Select, Signal } from '@/ui'
import { upload } from './box'
import { Picture } from './picture'
import './dialogs.css'

interface Profile { id?: string; name?: string | null; last_name?: string | null; about?: string | null; phone?: string | null; username?: string | null }
interface Setting { key: string; value: string; exceptions?: boolean }
const base = (id: string) => `/linked/${encodeURIComponent(id)}`

const LABELS: Record<string, string> = {
  last: 'Last seen', online: 'Online', profile: 'Profile picture', status: 'About', about: 'About', phone: 'Phone number', groupadd: 'Who can add me to groups',
  readreceipts: 'Read receipts', calladd: 'Calls', calls: 'Calls', forwards: 'Forwarded messages link to me', messages: 'Who can message me',
}
const VALUES: Record<string, string> = { all: 'Everyone', contacts: 'My contacts', contact_blacklist: 'My contacts, except some', none: 'Nobody', match_last_seen: 'Same as last seen', known: 'Known numbers', off: 'Off' }
// What each setting may be, as each service offers it.
const CHOICES: Record<string, Record<string, string[]>> = {
  whatsapp: { last: ['all', 'contacts', 'none'], online: ['all', 'match_last_seen'], profile: ['all', 'contacts', 'none'], status: ['all', 'contacts', 'none'], groupadd: ['all', 'contacts'], readreceipts: ['all', 'none'], calladd: ['all', 'known'], messages: ['all', 'contacts'] },
  telegram: { last: ['all', 'contacts', 'none'], profile: ['all', 'contacts', 'none'], about: ['all', 'contacts', 'none'], phone: ['all', 'contacts', 'none'], groupadd: ['all', 'contacts', 'none'], calls: ['all', 'contacts', 'none'], forwards: ['all', 'contacts', 'none'] },
}

/** `standing`: how the account's connection is, said at the top; read again once it is `connected`. */
export function ProfileDialog({ account, service, connected, standing, onClose }: { account: string; service: string; connected: boolean; standing: ReactNode; onClose: () => void }) {
  const [unread, setUnread] = useState<string | null>(null)
  const [asked, setAsked] = useState(0)
  const [profile, setProfile] = useState<Profile | null>(null)
  const [privacy, setPrivacy] = useState<Setting[] | null>(null)
  const [name, setName] = useState('')
  const [last, setLast] = useState('')
  const [about, setAbout] = useState('')
  const [user, setUser] = useState('')
  const [busy, setBusy] = useState(false)
  const [picture, setPicture] = useState(0)
  const pick = useRef<HTMLInputElement>(null)
  const telegram = service === 'telegram'
  useEffect(() => {
    // One that is shown is not read again under the person's hands.
    if (profile) return
    setUnread(null)
    void coreGet<Profile>(`${base(account)}/profile`).then((p) => { setProfile(p); setName(p.name ?? ''); setLast(p.last_name ?? ''); setAbout(p.about ?? ''); setUser(p.username ?? '') }, (e: Error) => setUnread(e.message))
    void coreGet<Setting[]>(`${base(account)}/privacy`).then(setPrivacy, () => setPrivacy([]))
  }, [account, connected, asked])
  const save = async (change: Record<string, unknown>, done: string) => {
    setBusy(true)
    try { setProfile(await coreSend<Profile>('PATCH', `${base(account)}/profile`, change)); toast(done) } catch (e) { toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed') }
    setBusy(false)
  }
  const newPicture = async (file?: File) => {
    if (pick.current) pick.current.value = ''
    if (!file) return
    let given: string
    try { given = await upload(account, file) } catch (e) { toast(`Your picture is not changed. ${(e as Error).message}`, undefined, 'task-failed'); return }
    await save({ picture: given }, 'Your picture is changed.')
    setPicture((v) => v + 1)
  }
  const setOne = async (key: string, value: string) => {
    try { setPrivacy(await coreSend<Setting[]>('PUT', `${base(account)}/privacy/${encodeURIComponent(key)}`, { value })); toast(`${LABELS[key] ?? key}: ${VALUES[value] ?? value}.`) } catch (e) { toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const userOk = !telegram || user === '' || /^[A-Za-z][A-Za-z0-9_]{3,30}[A-Za-z0-9]$/.test(user)
  // Only what the person changed is sent: WhatsApp does not always give the about text, and nobody's is emptied for that. A
  // name of two parts is one.
  const renamed = name !== (profile?.name ?? '') || (telegram && last !== (profile?.last_name ?? ''))
  const change = {
    name: renamed ? name : undefined, last_name: renamed && telegram ? last : undefined,
    about: about !== (profile?.about ?? '') ? about : undefined, username: telegram && user !== (profile?.username ?? '') ? user : undefined,
  }
  const changed = Object.values(change).some((v) => v !== undefined)
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`Your ${telegram ? 'Telegram' : 'WhatsApp'} profile and privacy`} actions={<Button onClick={onClose}>Close</Button>}>
      {standing}
      {!profile ? (unread ? <Signal level="caution" actions={<Button size="sm" onClick={() => setAsked((n) => n + 1)}>Try again</Button>}>Your profile could not be read. {unread}</Signal> : <p className="app-empty"><Glyph name="task-running" busy /> Reading your profile…</p>) : (
        <div className="acc">
          <div className="acc__who">
            {profile.id && <Picture account={account} who={profile.id} name={profile.name ?? ''} size="xl" version={picture} />}
            <input ref={pick} type="file" accept="image/jpeg,image/png" hidden onChange={(e) => void newPicture(e.target.files?.[0])} />
            <div className="app-row" style={{ gap: 'var(--d-space-4)' }}>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => pick.current?.click()}><Icon icon={Camera} size="sm" />Change</Button>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => void save({ picture: '' }, 'Your picture is taken away.').then(() => setPicture((v) => v + 1))}><Icon icon={Trash2} size="sm" />Take away</Button>
            </div>
            <span className="d-type-caption d-text-tertiary">{[profile.phone, profile.username && `@${profile.username}`].filter(Boolean).join(' · ')}</span>
          </div>
          <form className="app-stack" style={{ gap: 'var(--d-space-10)' }} onSubmit={(e) => { e.preventDefault(); void save(change, 'Your profile is changed.') }}>
            <div className={telegram ? 'chr__pair' : undefined}>
              <label className="d-field"><span className="d-field__label">{telegram ? 'First name' : 'Name'}</span><input className="d-input" value={name} maxLength={64} onChange={(e) => setName(e.target.value)} /></label>
              {telegram && <label className="d-field"><span className="d-field__label">Last name</span><input className="d-input" value={last} maxLength={64} onChange={(e) => setLast(e.target.value)} /></label>}
            </div>
            <label className="d-field"><span className="d-field__label">{telegram ? 'Bio' : 'About'} <span className="d-text-tertiary">{about.length}/{telegram ? 70 : 139}</span></span><input className="d-input" value={about} maxLength={telegram ? 70 : 139} onChange={(e) => setAbout(e.target.value)} /></label>
            {telegram && (
              <label className="d-field"><span className="d-field__label">Username <span className="d-text-tertiary">people find you by t.me/{user || '…'}; empty takes it away</span></span>
                <input className="d-input" value={user} maxLength={32} spellCheck={false} autoCapitalize="off" aria-invalid={!userOk} onChange={(e) => setUser(e.target.value.replace(/^@/, '').trim())} />
                {!userOk && <span className="d-field__error">5 to 32 letters, digits or underscores, starting with a letter, not ending with an underscore.</span>}
              </label>
            )}
            <div><Button variant="primary" size="sm" type="submit" disabled={busy || !changed || !name.trim() || !userOk}>Save</Button></div>
          </form>
          <div className="acc__privacy">
            <p className="d-list__label">Privacy</p>
            {privacy === null && <p className="app-empty"><Glyph name="task-running" busy /> Reading your privacy…</p>}
            {privacy?.filter((s) => CHOICES[service]?.[s.key]).map((s) => {
              const choices = CHOICES[service][s.key]
              const options = (choices.includes(s.value) ? choices : [s.value, ...choices]).map((v) => ({ value: v, label: VALUES[v] ?? v }))
              return (
                <div key={s.key} className="acc__row">
                  <span>{LABELS[s.key] ?? s.key}{s.exceptions && <span className="d-type-caption d-text-tertiary"> · with exceptions made in Telegram, kept</span>}</span>
                  <Select label={LABELS[s.key] ?? s.key} value={s.value} options={options} onChange={(v) => void setOne(s.key, v)} />
                </div>
              )
            })}
          </div>
        </div>
      )}
    </Dialog>
  )
}
