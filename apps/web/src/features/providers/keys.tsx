/* Where the keys are kept: the system's keyring, or a file only the person's user can read, locked with a passphrase
   (DECISIONS U41) that systemd can give when it starts the server (U42). And which keys there are, never what they are. */
import { useState } from 'react'
import { KeyRound, LockKeyhole, LockKeyholeOpen, ServerCog } from 'lucide-react'
import { useOwnServers, type OwnServer } from '@/data/own-servers'
import { useProviders, vaultAct, type KeyFacts, type ProviderView, type SearchService, type VaultView } from '@/data/providers'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Icon, Section, SettingRow, Signal, Switch } from '@/ui'
import { longTime, plural, shortTime } from '@/ui/format'
import { Some } from '@/ui/list'
import { Main } from '@/ui/screen'

const least = 12
function Field({ label, value, set, fresh, help }: { label: string; value: string; set: (v: string) => void; fresh?: boolean; help?: string }) {
  return (
    <label className="d-field">
      <span className="d-field__label">{label}</span>
      <input className="d-input" type="password" autoComplete={fresh ? 'new-password' : 'current-password'} value={value} onChange={(e) => set(e.target.value)} />
      {help && <span className="d-field__help">{help}</span>}
    </label>
  )
}

export const vaultLocked = (v: VaultView | null) => Boolean(v && v.lock.set_up && !v.lock.unlocked)
/** Whether the lock is offered: where there is no keyring, or once it is set up. */
export const lockOffered = (v: VaultView) => v.new_keys_go_to !== 'keyring' || v.lock.set_up

/** What a key is called: the account it is of, where it is one of several. And its last four characters, only for a key that
    was given as one: of a password or a sign-in they would say nothing, and are nobody's to read. */
export function calledKey(k: KeyFacts, providers: ProviderView[] | null, search: SearchService[] | null, servers: OwnServer[] | null = null): { label: string; end: string | null } {
  for (const p of providers ?? []) for (const a of p.accounts) if (a.key?.name === k.name) return { label: `${p.name} · ${a.label}`, end: a.key.ends_with }
  const s = search?.find((x) => x.key?.name === k.name)
  if (s) return { label: s.name, end: k.ends_with }
  const own = servers?.find((x) => x.key?.name === k.name)
  return own ? { label: `${own.name} · your own server`, end: k.ends_with } : { label: k.label, end: null }
}

export function KeysMain({ vault }: { vault: VaultView }) {
  const lock = vault.lock, locked = vaultLocked(vault)
  const providers = useProviders((s) => s.providers), search = useProviders((s) => s.search), servers = useOwnServers((s) => s.servers)
  const [passphrase, setPassphrase] = useState('')
  const [again, setAgain] = useState('')
  const [now, setNow] = useState('')
  const [busy, setBusy] = useState(false)
  const [doing, setDoing] = useState<null | 'set' | 'change' | 'remove'>(null)
  const done = () => { setPassphrase(''); setAgain(''); setNow(''); setDoing(null) }
  const act = async (f: () => Promise<unknown>, said: string) => {
    setBusy(true)
    try { await f(); done(); toast(said, undefined, 'task-done') } catch (e) { toast((e as Error).message, undefined, 'task-failed') } finally { setBusy(false) }
  }
  const twice = passphrase.length >= least && passphrase === again
  const unlike = again !== '' && passphrase !== again ? 'It is not the same.' : undefined
  const run = {
    set: () => act(() => vaultAct('PUT', '/vault/passphrase', { passphrase }), 'The keys are locked with the passphrase.'),
    change: () => act(() => vaultAct('PUT', '/vault/passphrase', { passphrase, now }), 'The passphrase is changed.'),
    remove: () => act(() => vaultAct('DELETE', '/vault/passphrase', { passphrase }), 'The lock is taken away.'),
  }
  const ready = doing === 'set' ? twice : doing === 'change' ? twice && now !== '' : passphrase !== ''
  const systemd = lock.by.includes('systemd')
  return (
    <Main title="Keys" sub={locked ? 'Locked' : vault.keys.length ? plural(vault.keys.length, 'key') : undefined}>
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
        {locked && (
          <>
            <Signal level="caution">The keys wait for their passphrase, as each time the server starts{systemd ? ' (systemd did not unlock them: the server was started another way, or this computer changed)' : ''}. Until then models elsewhere and email cannot be asked; bots, linked accounts and schedules that need one wait, and go on after.</Signal>
            <form className="prov-line" onSubmit={(e) => { e.preventDefault(); void act(() => vaultAct('POST', '/vault/unlock', { passphrase }), 'Unlocked: what waited for a key goes on.') }}>
              <input className="d-input" type="password" autoComplete="current-password" autoFocus placeholder="The passphrase" aria-label="The passphrase" value={passphrase} onChange={(e) => setPassphrase(e.target.value)} />
              <Button type="submit" variant="primary" disabled={busy || !passphrase}><Icon icon={LockKeyholeOpen} size="sm" />{busy ? 'A moment…' : 'Unlock'}</Button>
            </form>
          </>
        )}
        {!locked && (
          <Section title="Where they are kept" about={lockOffered(vault) ? <><p>Where the system has no keyring, as on a server, keys are kept in a file only your user can read. A passphrase locks that file: on its own, or in a backup, it gives nothing away. Each time the server starts the keys wait for the passphrase, and what needs one waits with them.</p><p>On Linux, systemd can unlock them as it starts the server, with a credential sealed to this computer’s TPM: the file then gives nothing away anywhere else. The passphrase stays the way back in: without it, and without this computer, the keys are lost.</p></> : undefined}>
            <div className="d-settings">
              <SettingRow icon={vault.new_keys_go_to === 'keyring' ? LockKeyhole : KeyRound} label={vault.new_keys_go_to === 'keyring' ? 'In the system keyring' : lock.set_up ? 'In a file, locked with a passphrase' : 'In a plain file'} desc={lockOffered(vault) ? (lock.set_up ? 'It is unlocked now.' : 'Only your user can read it.') : vault.where_words}>
                {!lockOffered(vault) ? undefined : lock.set_up ? <>
                  <Button size="sm" variant="ghost" onClick={() => setDoing('remove')}>Take the lock away…</Button>
                  <Button size="sm" variant="ghost" onClick={() => setDoing('change')}>Change…</Button>
                  <Button size="sm" disabled={busy} onClick={() => void act(() => vaultAct('POST', '/vault/lock'), 'Locked: the server let go of their key.')}>Lock now</Button>
                </> : <Button size="sm" onClick={() => setDoing('set')}>Lock with a passphrase…</Button>}
              </SettingRow>
              {lock.set_up && lock.systemd_possible && (
                <SettingRow icon={ServerCog} label="Systemd unlocks them when it starts the server" desc="Sealed to this computer, so nothing waits after a restart.">
                  <Switch checked={systemd} disabled={busy} label="Systemd unlocks them when it starts the server" onChange={(on) => void act(() => vaultAct(on ? 'PUT' : 'DELETE', '/vault/systemd'), on ? 'systemd unlocks the keys when it starts the server.' : 'systemd unlocks the keys no more.')} />
                </SettingRow>
              )}
            </div>
          </Section>
        )}
        {vault.keys.length > 0 ? (
          <Section title="What is kept" about={<p>What each is for, and the last four characters of a provider’s key: none is ever shown again. Each is changed or deleted where it is used.</p>}>
            <ul className="d-settings prov-keys">
              <Some of={vault.keys}>{(k) => {
                const { label, end } = calledKey(k, providers, search, servers)
                return <li key={k.name}><Icon icon={KeyRound} /><span dir="auto" title={label}>{label}</span>{k.kept_in === 'locked' ? <small>locked</small> : end && <code>…{end}</code>}<small title={longTime(k.added_at)}>{shortTime(k.added_at)}</small></li>
              }}</Some>
            </ul>
          </Section>
        ) : !locked && <Empty compact icon={KeyRound} title="No keys yet" text="A key you give a provider, a search service or a mailbox is kept here." />}
      </div></div>
      {doing && (
        <Dialog open onOpenChange={(o) => !o && done()} title={doing === 'set' ? 'Lock the keys with a passphrase' : doing === 'change' ? 'Change the passphrase' : 'Take the lock away?'}
          text={doing === 'remove' ? 'The keys go back to the plain file only your user can read.' : 'Keep it somewhere safe: Demido cannot tell it to you, and without it the keys are lost.'}
          actions={<><Button onClick={done}>Cancel</Button><Button variant={doing === 'remove' ? 'danger' : 'primary'} disabled={busy || !ready} onClick={() => void run[doing]()}>{busy ? 'A moment…' : doing === 'set' ? 'Lock the keys' : doing === 'change' ? 'Change it' : 'Take the lock away'}</Button></>}>
          <form className="prov-form" onSubmit={(e) => { e.preventDefault(); if (ready && !busy) void run[doing]() }}>
            {doing === 'change' && <Field label="The passphrase now" value={now} set={setNow} />}
            <Field label={doing === 'change' ? 'The new passphrase' : 'The passphrase'} value={passphrase} set={setPassphrase} fresh={doing !== 'remove'} help={doing === 'remove' ? undefined : `${least} characters or more; a few words are easiest.`} />
            {doing !== 'remove' && <Field label="Once more" value={again} set={setAgain} fresh help={unlike} />}
            <button type="submit" hidden />
          </form>
        </Dialog>
      )}
    </Main>
  )
}
