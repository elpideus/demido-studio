/* What models elsewhere cost this month, all providers together: against the limits, and by model. */
import { useNavigate } from 'react-router'
import { Coins } from 'lucide-react'
import { showSettings } from '@/app/settings-at'
import { dollars, modelName, useProviders, type Spending } from '@/data/providers'
import { useSettings } from '@/data/settings'
import { CoreRow } from '@/features/settings/rows'
import { Button, Empty, NotBuilt, Section, Signal, Tip } from '@/ui'
import { plural } from '@/ui/format'
import { Fact, FactList, Fold, Some } from '@/ui/list'
import { Main } from '@/ui/screen'
import { monthEnd, nearLimit, OwnLimitRow } from './parts'

/** The day the prices were read, from the core's `2026-11-21`, as a person writes it. */
const readOn = (day: string) => { const at = Date.parse(day); return Number.isNaN(at) ? day : new Date(at).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', timeZone: 'UTC' }) }
const month = (at: number) => new Date(at).toLocaleDateString('en-GB', { month: 'long', year: 'numeric' })

export function SpendingMain({ s }: { s: Spending }) {
  const go = useNavigate()
  const providers = useProviders((x) => x.providers), search = useProviders((x) => x.search)
  const core = useSettings((x) => x.core)
  const named = (id: string) => providers?.find((p) => p.id === id)?.name ?? search?.find((x) => x.id === id)?.name ?? id
  // A limit of its own is shown for whoever has one, or could cost something.
  const paid = [...(providers ?? []).filter((p) => p.kind === 'api' && (p.accounts.length || s.limits?.some((l) => l.provider === p.id))), ...(search ?? []).filter((x) => x.key)]
  const rows = [...s.by_model].sort((a, b) => Number(b.counted) - Number(a.counted) || b.cost_usd - a.cost_usd)
  const most = Math.max(0, ...rows.map((r) => r.cost_usd))
  const part = s.limit_usd ? Math.min(100, (s.spent_usd / s.limit_usd) * 100) : 0
  const over = s.limit_usd !== null && s.spent_usd >= s.limit_usd
  return (
    <Main title="Spending" sub={month(s.since)} actions={<Button size="sm" variant="ghost" onClick={() => showSettings(go, 'providers')}>All settings</Button>}>
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
        <div className="prov-sum">
          <b>{dollars(s.spent_usd)}</b>
          <span>{s.limit_usd === null ? 'with no limit set' : `of the ${dollars(s.limit_usd)} you set`}</span>
          <small>Starts again on {monthEnd(s)}</small>
          {s.limit_usd !== null && <div className="d-meter" data-tone={part >= 80 ? 'caution' : undefined} role="meter" aria-valuenow={Math.round(part)} aria-valuemin={0} aria-valuemax={100} aria-label="Spent, of the month’s limit"><span style={{ '--d-meter': `${part}%` } as React.CSSProperties} /></div>}
        </div>
        {nearLimit(s.spent_usd, s.limit_usd) && <Signal level="caution">{over ? 'The month’s limit is reached: Demido sends nothing more to a paid model.' : 'Demido sends nothing more to a paid model once its count reaches the limit.'} Free models, and those on this computer, go on.</Signal>}
        <div className="app-cols">
        <div><Section title="Limits">
          <div className="d-settings">
            {['providers.monthlyLimit', 'providers.answerLimit'].flatMap((id) => (core[id] ? [<CoreRow key={id} entry={core[id]!} />] : []))}
            {paid.map((p) => <OwnLimitRow key={p.id} provider={p.id} name={p.name} label={`At most at ${p.name}`} />)}
          </div>
        </Section></div>
        <div>
        <Section title="By model" about={<><p>Demido counts every request it sends. Where a provider says what one cost, that is the figure; where it does not, it is the tokens it reported at the prices Demido read on {readOn(s.prices_read_on)}, at the regular price where there is a lower one for a while: above the bill, never below.</p><p>What a program such as Claude Code says it cost is held by your plan with its maker, and not by the limit here.</p></>}>
          {rows.length ? (
            <ul className="d-settings prov-spent">
              <Some of={rows}>{(r) => (
                <li key={`${r.provider}/${r.model}`} style={{ '--_part': most > 0 ? r.cost_usd / most : 0 } as React.CSSProperties}>
                  <span className="prov-model__text"><span><b title={`${r.provider}/${r.model}`}>{modelName(`${r.provider}/${r.model}`, providers)}</b></span>
                    <small>{named(r.provider)} · {plural(r.requests, 'request')}{r.input + r.output > 0 ? ` · ${r.input.toLocaleString('en-GB')} tokens read, ${r.output.toLocaleString('en-GB')} written` : ''}</small></span>
                  <Tip label={r.counted ? (r.exact ? 'The provider’s own figure.' : 'Counted by Demido from the tokens the provider reported.') : 'What the program said this cost. Your own plan with its maker holds it, not the limit here.'}><span className="prov-spent__cost">{dollars(r.cost_usd)}<small>{r.counted ? (r.exact ? '' : 'estimated') : 'its plan'}</small></span></Tip>
                </li>
              )}</Some>
            </ul>
          ) : <Empty compact icon={Coins} title="Nothing spent this month" text="Models on this computer cost nothing. What one elsewhere costs is counted here as you use it." />}
        </Section>
        <NotBuilt block>A limit of its own for each account, a provider’s own spending figures for Anthropic and Google (an ordinary key cannot ask), and a Claude plan’s limit before Claude Code has run once with it.</NotBuilt>
        </div>
        </div>
      </div></div>
    </Main>
  )
}

export function SpendingDetails({ s }: { s: Spending }) {
  const sum = (of: 'requests' | 'input' | 'output') => s.by_model.reduce((n, r) => n + r[of], 0).toLocaleString('en-GB')
  const plan = s.by_model.filter((r) => !r.counted).reduce((n, r) => n + r.cost_usd, 0)
  return (
    <Fold id="providers.sum" title="This month">
      <FactList>
        <Fact name={s.exact || !s.spent_usd ? 'Spent' : 'Spent, about'}>{dollars(s.spent_usd)}</Fact>
        {s.limit_usd !== null && <Fact name="Left of the limit">{dollars(Math.max(0, s.limit_usd - s.spent_usd))}</Fact>}
        {plan > 0 && <Fact name="Held by plans">{dollars(plan)}</Fact>}
        <Fact name="Requests">{sum('requests')}</Fact>
        <Fact name="Tokens read">{sum('input')}</Fact>
        <Fact name="Tokens written">{sum('output')}</Fact>
        <Fact name="Prices read on">{readOn(s.prices_read_on)}</Fact>
      </FactList>
    </Fold>
  )
}
