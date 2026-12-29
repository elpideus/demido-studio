/* Providers: where models can run besides this computer, what they cost, and the keys for them.
   Left: spending, each provider by its name with how it stands, model servers of the person's own, the programs on this
   computer, the search services, the keys. Middle: the one chosen. The address says which: `/providers/openrouter`,
   `/providers/own/lm-studio`, `/providers/search/brave`, `/providers/spending`. */
import { useRef } from 'react'
import { useLocation, useNavigate } from 'react-router'
import { Cloud, Coins, KeyRound } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { dollars, readProviders, useProviders, type ProviderView, type SearchService } from '@/data/providers'
import { Button, Signal, Skeleton } from '@/ui'
import { Face, Group, List, Place, Row } from '@/ui/list'
import { Main, Screen, Side } from '@/ui/screen'
import { KeysMain, vaultLocked } from './keys'
import { nearLimit, programReady, searchStanding, standing } from './parts'
import { OwnServerDetails, OwnServerMain, OwnServersGroup } from './own-server'
import { ProgramDetails, ProgramMain } from './program'
import { ProviderDetails, ProviderMain } from './provider'
import { SearchDetails, SearchMain } from './search'
import { SpendingDetails, SpendingMain } from './spending'
import './providers.css'

const ready = (p: ProviderView) => (p.kind === 'program' ? programReady(p) : p.accounts.length > 0)
/** What opens when nothing was asked for: the keys if they are locked, else the first provider that is set up. */
export function firstPlace(providers: ProviderView[] | null, locked: boolean): string {
  if (locked) return 'keys'
  return providers?.find((p) => p.kind === 'api' && ready(p))?.id ?? providers?.find(ready)?.id ?? providers?.find((p) => p.kind === 'api')?.id ?? 'spending'
}

function Providers() {
  const go = useNavigate()
  const { providers, vault, spending, search, error } = useProviders()
  const asked = decodeURIComponent(useLocation().pathname.replace(/^\/?providers\/?/, '')).replace(/\/$/, '')
  const locked = vaultLocked(vault)
  const at = asked || (providers && vault ? firstPlace(providers, locked) : '')
  const last = useRef(asked || 'first')
  if (asked) last.current = asked
  const open = (to: string) => go(`/providers/${to}`)
  const p = providers?.find((x) => x.id === at)
  // One of the person's own servers, or `own` for none yet.
  const own = at === 'own' ? '' : at.startsWith('own/') ? at.slice(4) : null
  const s = at.startsWith('search/') ? search?.find((x) => `search/${x.id}` === at) : undefined
  const cost = (usd: number) => (usd > 0 ? dollars(usd) : undefined)

  const row = (x: ProviderView) => <Row key={x.id} name={x.name} title={x.name} lead={<Face size="sm" name={x.name} seed={x.id} />} sub={standing(x)} end={cost(x.spent_usd)} quiet={!ready(x) && !x.chosen.length} current={at === x.id} onSelect={() => open(x.id)} />
  const service = (x: SearchService) => <Row key={x.id} name={x.name} title={x.name} lead={<Face size="sm" name={x.name} seed={x.id} />} sub={searchStanding(x)} end={cost(x.spent_usd)} quiet={!x.key || !x.on} current={at === `search/${x.id}`} onSelect={() => open(`search/${x.id}`)} />
  return (
    <Screen name="providers" place={last.current} start={asked ? 'main' : 'list'}
      details={p ? (p.kind === 'program' ? <ProgramDetails p={p} /> : <ProviderDetails p={p} spending={spending} />) : own ? <OwnServerDetails id={own} /> : s ? <SearchDetails s={s} /> : at === 'spending' && spending ? <SpendingDetails s={spending} /> : undefined}>
      <Side icon={Cloud} title="Providers">
        <List label="Providers">
          <Place icon={Coins} name="Spending" current={at === 'spending'} onSelect={() => open('spending')} tone={spending && nearLimit(spending.spent_usd, spending.limit_usd) ? 'caution' : undefined} count={spending ? dollars(spending.spent_usd) : undefined} />
          <Place icon={KeyRound} name="Keys" current={at === 'keys'} onSelect={() => open('keys')} tone={locked ? 'caution' : undefined} count={locked ? 'Locked' : vault?.keys.length} />
          {!providers && !error && <Skeleton rows={5} lead />}
          {providers && <Group label="Models elsewhere">{providers.filter((x) => x.kind !== 'program').map(row)}</Group>}
          <OwnServersGroup at={at} />
          {providers?.some((x) => x.kind === 'program') && <Group label="Programs on this computer">{providers.filter((x) => x.kind === 'program').map(row)}</Group>}
          {search && search.length > 0 && <Group label="Search the web">{search.map(service)}</Group>}
        </List>
      </Side>
      {p && vault ? (p.kind === 'program' ? <ProgramMain key={p.id} p={p} /> : <ProviderMain key={p.id} p={p} vault={vault} onKeys={() => open('keys')} />)
        : own !== null ? <OwnServerMain key={own} id={own} />
        : s && vault ? <SearchMain key={s.id} s={s} where={vault.where_words} />
          : at === 'spending' && spending ? <SpendingMain s={spending} />
            : at === 'keys' && vault ? <KeysMain vault={vault} />
              : <Main title={asked && providers ? asked : undefined}><div className="prov-blank">
                {error ? <Signal level="caution" actions={<Button size="sm" onClick={() => void readProviders()}>Try again</Button>}>The providers could not be read. {error}</Signal>
                  : !providers || !vault ? <Skeleton rows={5} />
                    : <Signal level="note" actions={<Button size="sm" onClick={() => open(firstPlace(providers, locked))}>See what there is</Button>}>There is no provider by that name.</Signal>}
              </div></Main>}
    </Screen>
  )
}

export const feature: Feature = { id: 'providers', title: 'Providers', icon: Cloud, group: 'system', order: 0, path: 'providers', Page: Providers }
