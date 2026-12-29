/* A search service the person can give a key for (Brave, Exa, Tavily): asked first, before the free ones, and counted with
   the month's spending. */
import { useState } from 'react'
import { ExternalLink, KeyRound, ListOrdered, Trash2 } from 'lucide-react'
import { useNavigate } from 'react-router'
import { showSettings } from '@/app/settings-at'
import { openOutside } from '@/data/outside'
import { dollars, removeSearchKey, setSearchKey, type SearchService } from '@/data/providers'
import { setSetting } from '@/data/settings'
import { Button, Dialog, Empty, Icon, Section, SettingRow, Switch, type MenuEntry } from '@/ui'
import { Fact, FactList, Fold, List, Row } from '@/ui/list'
import { Main } from '@/ui/screen'
import { longTime, shortTime } from '@/ui/format'
import { OwnLimitRow, plainAddress, searchStanding } from './parts'

function KeyDialog({ s, where, onClose }: { s: SearchService; where: string; onClose: () => void }) {
  const [value, setValue] = useState('')
  const [saving, setSaving] = useState(false)
  const save = async () => {
    if (!value.trim() || saving) return
    setSaving(true)
    const done = await setSearchKey(s, value.trim())
    setSaving(false)
    if (done) onClose()
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={s.key ? `Replace the ${s.name} key` : `Add your ${s.name} key`}
      text={<>{where} It is never shown again: only its last four characters. It is sent only to {s.name}, with the words of a search.</>}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!value.trim() || saving} onClick={() => void save()}>{saving ? 'A moment…' : 'Keep the key'}</Button></>}>
      <form className="prov-form" onSubmit={(e) => { e.preventDefault(); void save() }}>
        <label className="d-field">
          <span className="d-field__label">API key</span>
          <input className="d-input d-input--mono" type="password" autoComplete="off" spellCheck={false} autoFocus placeholder="Paste the key" value={value} onChange={(e) => setValue(e.target.value)} />
          <span className="d-field__help">No key yet? Get one at <a href={s.keys_at} target="_blank" rel="noreferrer noopener">{plainAddress(s.keys_at)}</a>. {s.name} bills it, not Demido.</span>
        </label>
      </form>
    </Dialog>
  )
}

export function SearchMain({ s, where }: { s: SearchService; where: string }) {
  const go = useNavigate()
  const [adding, setAdding] = useState(false)
  const [removing, setRemoving] = useState(false)
  const menu: MenuEntry[] = [
    { label: s.key ? 'Replace the key…' : 'Add your key…', lead: <Icon icon={KeyRound} size="sm" />, onSelect: () => setAdding(true) },
    { label: `Keys at ${s.name}`, hint: plainAddress(s.keys_at).split('/')[0], lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => openOutside(s.keys_at) },
    ...(s.key ? [{ kind: 'sep' } as MenuEntry, { label: 'Delete the key…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setRemoving(true) } as MenuEntry] : []),
  ]
  return (
    <Main title={s.name} menu={menu} sub={searchStanding(s)} actions={s.key ? undefined : <Button size="sm" variant="primary" onClick={() => setAdding(true)}><Icon icon={KeyRound} size="sm" />Add your key</Button>}>
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
        {s.key ? (
          <Section title="Searching with your key" about={<><p>A search goes first to the services you gave a key for, then to the free ones. Only the words of a search go to the service.</p><p>Each search is counted with the month’s spending at the service’s list price, and stops at the month’s limit. Its free credits are not taken off, so the count is above the bill.</p><p>Brave’s and Exa’s terms forbid keeping their results, so a search there is asked again rather than kept.</p></>}>
            <div className="d-settings">
              <SettingRow icon={ListOrdered} label={`Ask ${s.name} first`} desc="Turned off, the key is kept and not used."><Switch checked={s.on} onChange={(v) => setSetting(s.setting, v)} label={`Use ${s.name}`} /></SettingRow>
              <SettingRow icon={KeyRound} label={`The key ending in …${s.key.ends_with}`} desc={s.key.kept_in === 'keyring' ? 'In the system keyring.' : 'In a file only your user can read.'}><Button size="sm" variant="ghost" onClick={() => setAdding(true)}>Replace…</Button></SettingRow>
              <OwnLimitRow provider={s.id} name={s.name} />
            </div>
          </Section>
        ) : (
          <Empty compact icon={KeyRound} title="Searches work without it" text={`The free services answer searches now. With a key of yours, ${s.name} is asked first: better results, at ${dollars(s.price_usd * 1000)} for a thousand searches. Free there: ${s.free}.`}
            action={<><a className="d-button d-button--ghost" href={s.keys_at} target="_blank" rel="noreferrer noopener"><Icon icon={ExternalLink} size="sm" />Get a key</a><Button variant="ghost" onClick={() => showSettings(go, 'web')}>How Demido searches</Button></>} />
        )}
      </div></div>
      {adding && <KeyDialog s={s} where={where} onClose={() => setAdding(false)} />}
      {removing && (
        <Dialog open onOpenChange={(o) => !o && setRemoving(false)} title={`Delete the ${s.name} key?`} text={<>Searches go on with the free services. The key still works at {s.name} until you revoke it there.</>}
          actions={<><Button onClick={() => setRemoving(false)}>Keep it</Button><Button variant="danger" onClick={() => { setRemoving(false); void removeSearchKey(s) }}>Delete the key</Button></>} />
      )}
    </Main>
  )
}

export function SearchDetails({ s }: { s: SearchService }) {
  return (
    <>
      <Fold id="providers.month" title="This month">
        <FactList>
          <Fact name="Spent">{dollars(s.spent_usd)}</Fact>
          <Fact name="Searches">{s.searches.toLocaleString('en-GB')}</Fact>
        </FactList>
      </Fold>
      <Fold id="providers.about" title="About it">
        <FactList>
          <Fact name="A thousand searches">{dollars(s.price_usd * 1000)}</Fact>
          <Fact name="Free there">{s.free}</Fact>
          {s.key && <Fact name="Key added" title={longTime(s.key.added_at)}>{shortTime(s.key.added_at)}</Fact>}
        </FactList>
        <List label="Elsewhere"><Row lead={<Icon icon={ExternalLink} />} title="Your keys there" opens={false} onSelect={() => openOutside(s.keys_at)} /></List>
      </Fold>
    </>
  )
}
