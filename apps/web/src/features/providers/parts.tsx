/* What the pages of Providers share: a measure of what was used, a limit of one's own, and what a thing is called. */
import { Coins } from 'lucide-react'
import { dollars, setProviderLimit, useProviders, type ProviderView, type SearchService, type Spending } from '@/data/providers'
import { Select, SettingRow } from '@/ui'
import { count, dayMonth, shortSize } from '@/ui/format'

export const plainAddress = (url: string) => url.replace(/^https?:\/\//, '').replace(/\/$/, '')
export const monthEnd = (s: Spending) => dayMonth(s.until)
export const nearLimit = (used: number, limit: number | null) => limit !== null && limit > 0 && used >= limit * 0.8

/** What was used of something, in words, and as a bar where there is an end to it. */
export function Meter({ label, used, limit, unit, note }: { label: string; used: number; limit: number | null; unit: string; note?: string }) {
  const part = limit ? Math.min(100, (used / limit) * 100) : 0
  const show = (n: number) => (unit === '$' ? dollars(n) : unit === 'bytes' ? shortSize(n) : `${count(n)}${unit}`)
  return (
    <div className="prov-meter">
      <span>{label}</span>
      <span>{show(used)}{limit !== null ? ` of ${show(limit)}` : ''}{note ? ` · ${note}` : ''}</span>
      {limit !== null && <div className="d-meter" data-tone={part >= 80 ? 'caution' : undefined} role="meter" aria-valuenow={Math.round(part)} aria-valuemin={0} aria-valuemax={100} aria-label={label}><span style={{ '--d-meter': `${part}%` } as React.CSSProperties} /></div>}
    </div>
  )
}

const LIMITS = [1, 2, 5, 10, 20, 50, 100]
/** A provider's own limit for the month (DECISIONS U47), besides the one for all of them together. */
export function OwnLimitRow({ provider, name, label = 'At most here in a month' }: { provider: string; name: string; label?: string }) {
  const limit = useProviders((s) => s.spending?.limits?.find((l) => l.provider === provider))
  const options = [{ value: 'none', label: 'No limit of its own' }, ...[...new Set([...LIMITS, ...(limit ? [limit.usd] : [])])].sort((a, b) => a - b).map((n) => ({ value: String(n), label: `$${n} a month` }))]
  return (
    <SettingRow icon={Coins} label={label} desc={limit ? (limit.spent_usd >= limit.usd ? `Reached: ${dollars(limit.spent_usd)} is spent, so nothing more is sent there.` : `${dollars(limit.spent_usd)} of it is spent.`) : 'The limit for all of them together holds it.'} changed={Boolean(limit)} onReset={() => void setProviderLimit(provider, null)}>
      <Select label={`The most ${name} may cost in a month`} value={limit ? String(limit.usd) : 'none'} onChange={(v) => void setProviderLimit(provider, v === 'none' ? null : Number(v))} options={options} />
    </SettingRow>
  )
}

/** Whether a program can be used: Demido has it, it runs, and where it needs an account, one is signed in. */
export function programProblem(p: ProviderView): string | null {
  const found = p.program
  // What is said about signing in is said by each account.
  return found?.path && found.problem && !/signed in|no account/.test(found.problem) ? found.problem : null
}
export const programReady = (p: ProviderView) => Boolean(p.program?.path) && !programProblem(p) && (!p.takes_accounts || p.accounts.some((a) => a.signed_in?.startsWith('with')))

const some = (n: number, one: string, many = `${one}s`) => (n === 1 ? `1 ${one}` : `${n} ${many}`)
/** How it stands, in the line under its name. */
export function standing(p: ProviderView): string {
  const models = p.chosen.length ? some(p.chosen.length, 'model') : null
  if (p.kind === 'program') {
    if (p.downloading) return 'Downloading'
    if (!p.copy) return 'Not downloaded'
    const signed = p.accounts.filter((a) => a.signed_in?.startsWith('with')).length
    return [programProblem(p) ? 'Has a problem' : !p.takes_accounts ? 'Ready' : signed ? `${some(signed, 'account')} signed in` : 'Not signed in', models].filter(Boolean).join(' · ')
  }
  return [p.accounts.length ? some(p.accounts.length, 'key') : p.id === 'openrouter' && p.chosen.length ? 'No key' : 'No key yet', models].filter(Boolean).join(' · ')
}
export const searchStanding = (s: SearchService) => (!s.key ? 'No key yet' : s.on ? `Asked first · ${some(s.searches, 'search', 'searches')}` : 'Turned off')
