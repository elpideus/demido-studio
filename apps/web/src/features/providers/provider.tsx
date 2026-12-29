/* A provider over the network: its keys, the models chosen there, what it may cost, and what it cost this month. */
import { useState } from 'react'
import { ExternalLink, KeyRound, ListPlus, Plus } from 'lucide-react'
import { dollars, useProviders, type ProviderView, type Spending, type VaultView } from '@/data/providers'
import { openOutside } from '@/data/outside'
import { Brief, Button, Empty, Icon, Section, Signal, type MenuEntry } from '@/ui'
import { Fact, FactList, Fold, List, Row } from '@/ui/list'
import { Main } from '@/ui/screen'
import { AccountDialog, Accounts, type Editing } from './accounts'
import { Chosen, ModelsDialog } from './choose'
import { monthEnd, OwnLimitRow, plainAddress, standing } from './parts'

export function ProviderMain({ p, vault, onKeys }: { p: ProviderView; vault: VaultView; onKeys: () => void }) {
  const [editing, setEditing] = useState<Editing | null>(null)
  const [choosing, setChoosing] = useState(false)
  const has = p.accounts.length > 0
  // OpenRouter says which models it has without a key.
  const may = has || p.id === 'openrouter'
  const locked = vault.lock.set_up && !vault.lock.unlocked
  const spending = useProviders((s) => s.spending)
  const own = spending?.limits?.find((l) => l.provider === p.id)
  const stopped = own && own.spent_usd >= own.usd ? 'Its own limit for the month is reached' : spending && spending.limit_usd !== null && spending.spent_usd >= spending.limit_usd ? 'The month’s limit is reached' : null
  const menu: MenuEntry[] = [
    { label: 'Choose models…', lead: <Icon icon={ListPlus} size="sm" />, disabled: !may, onSelect: () => setChoosing(true) },
    { label: has ? 'Add another key…' : 'Add your key…', lead: <Icon icon={Plus} size="sm" />, onSelect: () => setEditing({ mode: 'add' }) },
    { kind: 'sep' },
    { label: `Keys at ${p.name}`, hint: plainAddress(p.keys_at).split('/')[0], lead: <Icon icon={ExternalLink} size="sm" />, onSelect: () => openOutside(p.keys_at) },
  ]
  return (
    <Main title={p.name} menu={menu} sub={standing(p)}
      actions={has ? <Button size="sm" variant="primary" onClick={() => setChoosing(true)}>Choose models…</Button> : <>{may && <Button size="sm" onClick={() => setChoosing(true)}>Choose models…</Button>}<Button size="sm" variant="primary" onClick={() => setEditing({ mode: 'add' })}><Icon icon={KeyRound} size="sm" />Add your key</Button></>}>
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
        <Brief text={p.note} />
        {locked && has && <Signal level="caution" actions={<Button size="sm" onClick={onKeys}>Unlock them</Button>}>The keys are locked, so {p.name} cannot be asked anything until you give their passphrase.</Signal>}
        {has && stopped && <Signal level="caution">{stopped}: Demido sends nothing more to a paid model of {p.name} until {spending ? monthEnd(spending) : 'next month'}, or until you raise it. Free models go on.</Signal>}
        {!has && p.chosen.length > 0 && <Signal level="caution" actions={<Button size="sm" onClick={() => setEditing({ mode: 'add' })}>Add your key</Button>}>Models are chosen here, and there is no key: sessions with them cannot be answered until you add one.</Signal>}
        <div className="app-cols">
        {has && (
          <div><Section title={p.accounts.length > 1 ? 'Keys' : 'Key'} action={<Button size="sm" onClick={() => setEditing({ mode: 'add' })}><Icon icon={Plus} size="sm" />Add another key</Button>}
            about={<><p>{vault.where_words}</p><p>A session uses the default unless you pick another account in its header. Each key is sent only for the sessions that use it, and what each cost is counted on its own; the month’s limit holds them together.</p></>}>
            <Accounts p={p} onEdit={setEditing} />
          </Section></div>
        )}
        <div>
        {p.chosen.length > 0 ? <Section title="Models for sessions" about={<p>Demido sends nothing to a model that is not chosen. What is said in a session with one of these goes to {p.name}, and costs what it asks.</p>}><Chosen p={p} /></Section>
          : has && <Empty compact icon={ListPlus} title="No model is chosen yet" text="A session can use a model here once you choose it." action={<Button onClick={() => setChoosing(true)}>Choose models…</Button>} />}
        {!has && !p.chosen.length && <Empty compact icon={KeyRound} title="It needs a key of yours" text={`${p.name} gives you one on its own page, and bills what you use. What you say to its models goes to ${p.name}.`}
          action={<a className="d-button d-button--ghost" href={p.keys_at} target="_blank" rel="noreferrer noopener"><Icon icon={ExternalLink} size="sm" />Get a key</a>} />}
        {(has || p.chosen.length > 0) && <Section title="What it may cost"><div className="d-settings"><OwnLimitRow provider={p.id} name={p.name} /></div></Section>}
        </div>
        </div>
      </div></div>
      {editing && <AccountDialog p={p} editing={editing} where={vault.where_words} onClose={() => setEditing(null)} />}
      {choosing && <ModelsDialog p={p} onClose={() => setChoosing(false)} />}
    </Main>
  )
}

export function ProviderDetails({ p, spending }: { p: ProviderView; spending: Spending | null }) {
  const mine = spending?.by_model.filter((s) => s.provider === p.id) ?? []
  const sum = (of: 'requests' | 'input' | 'output') => mine.reduce((n, s) => n + s[of], 0)
  const limit = useProviders((s) => s.spending?.limits?.find((l) => l.provider === p.id))
  const kept = p.accounts.map((a) => a.key?.kept_in).find(Boolean)
  return (
    <>
      <Fold id="providers.month" title="This month">
        <FactList>
          <Fact name={p.spent_exact || !p.spent_usd ? 'Spent' : 'Spent, about'}>{dollars(p.spent_usd)}</Fact>
          {limit && <Fact name="Its own limit">{dollars(limit.usd)}</Fact>}
          <Fact name="Requests">{sum('requests').toLocaleString('en-GB')}</Fact>
          <Fact name="Tokens read">{sum('input').toLocaleString('en-GB')}</Fact>
          <Fact name="Tokens written">{sum('output').toLocaleString('en-GB')}</Fact>
        </FactList>
      </Fold>
      <Fold id="providers.about" title="About it">
        <FactList>
          <Fact name="Runs">at {p.name}</Fact>
          <Fact name="Billed by">{p.name}</Fact>
          <Fact name="Key kept in">{kept === 'keyring' ? 'the keyring' : kept === 'locked' ? 'a locked file' : kept ? 'a file' : 'no key yet'}</Fact>
          <Fact name="Models chosen">{p.chosen.length}</Fact>
        </FactList>
        <List label="Elsewhere"><Row lead={<Icon icon={ExternalLink} />} title="Your keys there" opens={false} onSelect={() => openOutside(p.keys_at)} /></List>
      </Fold>
    </>
  )
}
