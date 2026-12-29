/* Models elsewhere: the person's accounts at each provider (keys, Claude Code's sign-ins), the
   models chosen there, and what they cost.

   A key goes to the core once and never comes back: what this page can know of one is its name, where it is
   kept and its last four characters. Read once when a core is found, and again when the core says an account,
   a choice or a cost changed. */
import { useMemo } from 'react'
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import { ownModels, ownParts, serverOf, useOwnServers, type OwnServer, type RunsAt } from './own-servers'
import { toast } from './toasts'

export interface KeyFacts { name: string; label: string; kept_in: 'keyring' | 'file' | 'locked'; ends_with: string; added_at: number }
/** The file's lock (DECISIONS U41, U42): a passphrase, and systemd when the server starts. */
export interface LockFacts { set_up: boolean; by: ('passphrase' | 'systemd')[]; unlocked: boolean; systemd_possible: boolean; credential: string }
export interface VaultView { new_keys_go_to: 'keyring' | 'file' | 'locked'; where_words: string; lock: LockFacts; keys: KeyFacts[]; known: { name: string; label: string }[] }
/** `price_from`: `provider` (it says so), `table` (Demido's table, read on a stated day), `highest` (not in the table: the provider's highest is counted), `own` (a server of the person's own: nothing), `unknown`. Prices in dollars per million tokens. */
export interface RemoteModel {
  id: string; provider: string; name: string; context_length: number | null; most_written: number | null
  price_in: number | null; price_out: number | null; price_from: 'provider' | 'table' | 'highest' | 'plan' | 'program' | 'own' | 'unknown'; free: boolean
  thinking: string[]; always_thinks: boolean; takes: string[]; chosen: boolean
  /** What to know first: what a free model does with what is sent to it. */
  note?: string | null
  /** Where what is sent to it goes. */
  place?: RunsAt
  /** The person's name for the server it is on, for one of their own. */
  server?: string | null
  /** What neither its server nor the person said of it: `context`, `images`, `thinking`. */
  unknown?: string[]
}
/** A program on this computer (Claude Code, OpenCode): where it is, its version, how it is signed in (never the login itself).
    `contained`: for Claude Code, whether it said it keeps to the profile Demido gave it; false, and it is not run. */
export interface Found { provider: string; path: string | null; version: string | null; signed_in: string | null; problem: string | null; contained?: boolean | null }
/** A program's plan limit, as it last said it while it ran. `used` from 0 to 1. */
export interface PlanLimit { status: 'allowed' | 'allowed_warning' | 'rejected' | string; resets_at: number | null; used: number | null; said_at: number }
/** Demido's own copy of a program, kept unchanged in its folder. */
export interface Kept { provider: string; version: string; path: string; size: number; checked: string; from: string; kept_at: number }
export interface Downloading { version: string; done: number; total: number | null }
export interface Latest { provider: string; version: string; size: number | null }
/** Claude Code's own sign-in, under way: `url` is Anthropic's page, for when no browser opened. */
export interface SignIn { state: 'started' | 'done' | 'failed'; url: string | null; said: string | null }
/** One of the person's accounts at a provider: a key for an API, a sign-in of its own for Claude Code. `label` is the person's own name for it. */
export interface ProviderAccount {
  id: string; provider: string; label: string; is_default: boolean; key: KeyFacts | null
  signed_in: string | null; signing: SignIn | null; sign_in_command: string | null; plan: PlanLimit | null
  spent_usd: number; created_at: number
}
/** `kind`: `api` (Demido asks the model itself) or `program` (a program runs its own loop: always Demido's own copy). */
export interface ProviderView {
  id: string; name: string; kind: 'api' | 'program'; program: Found | null
  copy: Kept | null; downloading: Downloading | null
  keys_at: string; note: string; accounts: ProviderAccount[]; takes_accounts: boolean; chosen: RemoteModel[]; spent_usd: number; spent_exact: boolean
}
/** `counted`: whether it counts toward the month's limit. A program's use does not: its plan holds it. */
export interface Spent { provider: string; model: string; requests: number; input: number; output: number; cost_usd: number; exact: boolean; counted: boolean }
/** A provider's own limit for the month (DECISIONS U47), with what it spent. */
export interface ProviderLimit { provider: string; usd: number; spent_usd: number }
export interface Spending { since: number; until: number; limit_usd: number | null; spent_usd: number; exact: boolean; prices_read_on: string; by_model: Spent[]; limits?: ProviderLimit[] }
export interface AccountLine { label: string; used: number; limit: number | null; unit: string; reset: string | null }
export interface Account { provider: string; lines: AccountLine[]; note: string | null }

/** A search service the person can give a key for (Brave, Exa, Tavily): asked first, before the free ones.
    `price_usd`: one search at its list price. `searches`, `spent_usd`: what was counted for its key this month. */
export interface SearchService {
  id: string; name: string; price_usd: number; free: string; keys_at: string; setting: string; on: boolean
  key: KeyFacts | null; searches: number; spent_usd: number
}

interface State {
  providers: ProviderView[] | null
  vault: VaultView | null
  spending: Spending | null
  search: SearchService[] | null
  error: string | null
}

export const useProviders = create<State>(() => ({ providers: null, vault: null, spending: null, search: null, error: null }))
const set = useProviders.setState

let reading: Promise<void> | null = null
let again = false
/** Asks the core for the providers, the vault and the month's spending. Several askers share one answer; one
    who asks while an answer is on its way gets one more, read after theirs: what they heard of may have
    happened after the first was asked (a turn's cost, written just after its plan limit was told). */
export function readProviders(): Promise<void> {
  if (reading) {
    again = true
    return reading
  }
  reading = (async () => {
    do {
      again = false
      try {
        const [providers, vault, spending, search] = await Promise.all([coreGet<ProviderView[]>('/providers'), coreGet<VaultView>('/vault'), coreGet<Spending>('/usage'), coreGet<SearchService[]>('/search/keys')])
        set({ providers, vault, spending, search, error: null })
      } catch (e) {
        set({ error: (e as Error).message })
      }
    } while (again)
  })().finally(() => { reading = null })
  return reading
}

const where = (k: KeyFacts) => (k.kept_in === 'keyring' ? 'the system keyring' : 'a file only your user can read')
const at = (provider: string, account?: string) => `/providers/${encodeURIComponent(provider)}/accounts${account ? `/${encodeURIComponent(account)}` : ''}`

/** Adds an account: an API's with its key, Claude Code's to be signed in. `label` empty: the core numbers it.
    The new account, or null with the reason shown. */
export async function addAccount(provider: string, label: string, key?: string): Promise<ProviderAccount | null> {
  try {
    const added = await coreSend<ProviderAccount>('POST', at(provider), { label: label.trim() || null, key: key ?? null })
    if (added.key) toast(`Kept: ${added.label}, the key ending in …${added.key.ends_with}, in ${where(added.key)}.`, undefined, 'task-done')
    await readProviders()
    return added
  } catch (e) {
    toast(`${key ? 'The key was not kept' : 'The account was not added'}. ${(e as Error).message}`, undefined, 'task-failed')
    return null
  }
}

/** Renames an account, or makes it the default. False, with the reason shown, when it was not changed. */
export async function changeAccount(provider: string, account: string, change: { label?: string; default?: boolean }): Promise<boolean> {
  try {
    await coreSend('PATCH', at(provider, account), change)
    await readProviders()
    return true
  } catch (e) {
    toast(`Not changed. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

/** Keeps the person's key for a search service, in place of one kept before. False, with the reason shown, when it was not kept. */
/** Sets a provider's own limit for the month, or takes it away (`null`) (DECISIONS U47). */
export async function setProviderLimit(provider: string, usd: number | null): Promise<boolean> {
  try {
    const spending = await coreSend<Spending>('PUT', `/providers/${encodeURIComponent(provider)}/limit`, { usd })
    useProviders.setState({ spending })
    return true
  } catch (e) {
    toast(`No limit set. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

export async function setSearchKey(service: SearchService, value: string): Promise<boolean> {
  try {
    const changed = await coreSend<SearchService>('PUT', `/search/keys/${encodeURIComponent(service.id)}`, { value })
    if (changed.key) toast(`Kept: the ${service.name} key ending in …${changed.key.ends_with}, in ${where(changed.key)}. A search asks ${service.name} first now.`, undefined, 'task-done')
    await readProviders()
    return true
  } catch (e) {
    toast(`The key was not kept. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

/** Deletes the key for a search service: searches go on with the free services. */
export async function removeSearchKey(service: SearchService) {
  try {
    await coreSend('DELETE', `/search/keys/${encodeURIComponent(service.id)}`)
    toast(`The ${service.name} key is deleted. Searches go on with the free services. It still works at ${service.name} until you revoke it there.`, undefined, 'task-done')
  } catch (e) {
    toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed')
  }
  await readProviders()
}

/** Gives an account another key. False, with the reason shown, when it was not kept. */
export async function replaceKey(provider: string, account: string, value: string): Promise<boolean> {
  try {
    const changed = await coreSend<ProviderAccount>('PUT', `${at(provider, account)}/key`, { value })
    if (changed.key) toast(`Kept: ${changed.label} has the key ending in …${changed.key.ends_with} now, in ${where(changed.key)}.`, undefined, 'task-done')
    await readProviders()
    return true
  } catch (e) {
    toast(`The key was not kept. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

export async function removeAccount(provider: string, account: ProviderAccount) {
  try {
    await coreSend('DELETE', at(provider, account.id))
    toast(account.key ? `${account.label} is deleted, with its key.` : `${account.label} is deleted, with its profile and login.`, undefined, 'task-done')
  } catch (e) {
    toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed')
  }
  await readProviders()
}

/** The account sessions use unless they name another. */
export function defaultAccount(p: ProviderView | undefined): ProviderAccount | undefined {
  return p?.accounts.find((a) => a.is_default) ?? p?.accounts[0]
}

/** The models a provider has, as it says. `fresh`: ask it now, not from what the core kept. Throws with the core's words. */
export function listModels(provider: string, fresh = false): Promise<RemoteModel[]> {
  return coreGet<RemoteModel[]>(`/providers/${encodeURIComponent(provider)}/models${fresh ? '?fresh=true' : ''}`)
}

/** Chooses a model so that sessions may use it, or lets it go. */
export async function choose(provider: string, model: string, chosen: boolean): Promise<boolean> {
  try {
    await coreSend('PUT', `/providers/${encodeURIComponent(provider)}/chosen`, { model, chosen })
    await readProviders()
    return true
  } catch (e) {
    toast(`${chosen ? 'Not chosen' : 'Not let go'}. ${(e as Error).message}`, undefined, 'task-failed')
    return false
  }
}

/** Downloads Demido's own copy of a program. Its progress comes as news. */
export async function downloadCopy(provider: string) {
  try {
    await coreSend('POST', `/providers/${provider}/program`)
  } catch (e) {
    toast(`Not downloaded. ${(e as Error).message}`, undefined, 'task-failed')
  }
  await readProviders()
}

export async function stopDownload(provider: string) {
  await coreSend('DELETE', `/providers/${provider}/program/download`).catch(() => {})
  await readProviders()
}

export async function removeCopy(provider: string) {
  try {
    await coreSend('DELETE', `/providers/${provider}/program`)
    toast('Demido\'s copy is deleted. Its profiles (their settings and logins) are kept.', undefined, 'task-done')
  } catch (e) {
    toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed')
  }
  await readProviders()
}

export function latestCopy(provider: string): Promise<Latest> {
  return coreGet<Latest>(`/providers/${provider}/program/latest`)
}

/** Starts the program's own sign-in for one account, on its maker's page. */
export async function signIn(provider: string, account: string) {
  try {
    await coreSend('POST', `${at(provider, account)}/sign-in`)
  } catch (e) {
    toast(`The sign-in did not start. ${(e as Error).message}`, undefined, 'task-failed')
  }
  await readProviders()
}

/** What the provider itself says about an account. */
export function readAccount(provider: string, account: string): Promise<Account> {
  return coreGet<Account>(`/providers/${encodeURIComponent(provider)}/account?account=${encodeURIComponent(account)}`)
}

/** A model by the name a person knows it by: a provider's own name for it, a file's name for one on this computer. */
export function modelName(id: string, providers = useProviders.getState().providers): string {
  return chosenModels(providers).find((m) => m.id === id)?.name ?? ownParts(id)?.name ?? id.slice(id.indexOf('/') + 1)
}

/** The models a session may use besides those Demido runs itself: those on the person's own servers, and those chosen at
    every provider. */
export function chosenModels(providers: ProviderView[] | null, servers: OwnServer[] | null = useOwnServers.getState().servers): RemoteModel[] {
  return [...ownModels(servers), ...(providers?.flatMap((p) => p.chosen) ?? [])]
}
/** The same, drawn again when one of them changes. */
export function useChosenModels(): RemoteModel[] {
  const providers = useProviders((s) => s.providers)
  const servers = useOwnServers((s) => s.servers)
  return useMemo(() => chosenModels(providers, servers), [providers, servers])
}

/** Whether asking a model costs money: one at a provider that is not free there. Not one Demido runs, nor one on a server of
    the person's own. */
export const costsMoney = (model: string) => elsewhereAt(model) && !chosenAt(model)?.free
const elsewhereAt = (model: string) => model.includes('/') && !ownParts(model)
const chosenAt = (model: string) => useProviders.getState().providers?.flatMap((p) => p.chosen).find((m) => m.id === model)
/** The same in two or three words, beside a model's name; `undefined` for one that is the person's own. */
export function whatItCosts(model: string): string | undefined {
  if (!elsewhereAt(model)) return undefined
  const m = chosenAt(model)
  return m?.free ? 'free' : m?.price_from === 'plan' ? 'on your Claude plan' : m?.price_from === 'program' ? 'billed through OpenCode' : 'costs money'
}
/** Where a model runs, by name, for the end of a line: the person's name for the server, or the provider's. */
export const runsOn = (m: RemoteModel) => m.server ?? useProviders.getState().providers?.find((p) => p.id === m.provider)?.name ?? m.provider
/** Whether what is said to a model leaves this computer and the home network. */
export function leavesHome(model: string): boolean {
  if (!model.includes('/')) return false
  if (!ownParts(model)) return true
  return (chosenModels(null).find((m) => m.id === model)?.place ?? serverOf(model)?.place ?? 'elsewhere') === 'elsewhere'
}

/** Dollars, with as many places as an amount that small needs: $0.00, $0.0148, $3.40. */
export function dollars(n: number): string {
  if (n <= 0) return '$0.00'
  if (n < 1) return `$${n.toFixed(4)}`
  return `$${n.toFixed(2)}`
}

/** How many tokens a model holds, short: 131k, 1M. */
export function holds(tokens: number): string {
  return tokens >= 1_000_000 ? `${+(tokens / 1_000_000).toFixed(1)}M` : `${Math.round(tokens / 1000)}k`
}

/** A price per million tokens, in and out. */
export function priceOf(m: RemoteModel): string {
  if (m.price_from === 'own') return 'costs nothing'
  if (m.free) return 'free'
  if (m.price_from === 'plan') return 'billed by your Claude plan'
  if (m.price_from === 'program') return 'billed through the provider you set up in OpenCode'
  if (m.price_in === null || m.price_out === null) return 'price not known in advance'
  const p = (n: number) => (n < 0.1 ? n.toFixed(3) : n < 10 ? n.toFixed(2) : n.toFixed(0))
  return `$${p(m.price_in)} in · $${p(m.price_out)} out, a million tokens`
}

let started = false
/** Called once, when a core is found. */
export function startProviders() {
  if (started) return
  started = true
  void readProviders()
  onMissed(() => void readProviders())
  for (const kind of ['provider.account.added', 'provider.account.changed', 'provider.account.key', 'provider.account.removed', 'provider.model.chosen', 'provider.model.dropped', 'provider.used', 'provider.plan']) onCoreEvent(kind, () => void readProviders())
  onCoreEvent('setting.changed', (e) => { if (e.subject === 'providers.monthlyLimit') void readProviders() })
  for (const kind of ['program.downloaded', 'program.removed', 'program.signin']) onCoreEvent(kind, () => void readProviders())
  onCoreEvent('provider.opencode.signin', () => void readProviders())
  for (const kind of ['vault.unlocked', 'vault.locked', 'vault.passphrase_set', 'vault.passphrase_removed', 'vault.systemd_on', 'vault.systemd_off']) onCoreEvent(kind, () => void readProviders())
  onCoreEvent('program.download.failed', (e) => { toast(`The download stopped. ${String(e.data.problem ?? '')}`, undefined, 'task-failed'); void readProviders() })
  // How far a download has come, told often: written into the list without asking the core again.
  onCoreEvent('program.download', (e) => {
    const providers = useProviders.getState().providers
    if (!providers || !e.subject) return
    const downloading = { version: String(e.data.version ?? ''), done: Number(e.data.done ?? 0), total: e.data.total == null ? null : Number(e.data.total) }
    set({ providers: providers.map((p) => (p.id === e.subject ? { ...p, downloading } : p)) })
  })
}

/** The keys' lock (DECISIONS U41 to U43): each answers the vault as it is now. */
export async function vaultAct(method: 'POST' | 'PUT' | 'DELETE', path: '/vault/unlock' | '/vault/lock' | '/vault/passphrase' | '/vault/systemd', body?: { passphrase: string; now?: string | null }): Promise<VaultView> {
  const vault = await coreSend<VaultView>(method, path, body)
  useProviders.setState({ vault })
  return vault
}

/** OpenCode signed in to providers of its own (DECISIONS U46), through OpenCode's own server. */
export interface SignInWay { kind: 'key' | 'oauth'; id: string | null; label: string | null }
export interface Integration { id: string; name: string; methods: SignInWay[]; connections: { id: string; label: string; method: string }[] }
export interface Attempt { attempt: string; url: string; instructions: string; code: boolean; paste: boolean }
export interface AttemptState { state: 'pending' | 'complete' | 'failed' | 'expired' | string; message: string | null }
const oc = '/providers/opencode/integrations'
export const openCodeIntegrations = () => coreGet<Integration[]>(oc)
export const openCodeKey = (id: string, key: string, label?: string) => coreSend<Integration[]>('POST', `${oc}/${encodeURIComponent(id)}/key`, { key, label })
export const openCodeOAuth = (id: string, method: string) => coreSend<Attempt>('POST', `${oc}/${encodeURIComponent(id)}/oauth`, { method })
export const openCodeOAuthState = (id: string, attempt: string) => coreGet<AttemptState>(`${oc}/${encodeURIComponent(id)}/oauth/${encodeURIComponent(attempt)}`)
export const openCodeOAuthCode = (id: string, attempt: string, code: string) => coreSend<boolean>('POST', `${oc}/${encodeURIComponent(id)}/oauth/${encodeURIComponent(attempt)}`, { code })
export const openCodeOAuthCancel = (id: string, attempt: string) => coreSend<boolean>('DELETE', `${oc}/${encodeURIComponent(id)}/oauth/${encodeURIComponent(attempt)}`)
export const openCodeRemove = (id: string, credential: string) => coreSend<Integration[]>('DELETE', `${oc}/${encodeURIComponent(id)}/sign-ins/${encodeURIComponent(credential)}`)
