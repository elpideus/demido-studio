/* Providers: the accounts at each, the models chosen, what they cost, and the keys. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router'
import { FakeCore, Refusal, settle } from './fake-core'
import type { KeyFacts, ProviderAccount, ProviderView, RemoteModel, Spending, VaultView } from '@/data/providers'

const key = (name: string, ends: string, more: Partial<KeyFacts> = {}): KeyFacts => ({ name, label: 'An API key', kept_in: 'file', ends_with: ends, added_at: 1, ...more })
const account = (id: string, label: string, more: Partial<ProviderAccount> = {}): ProviderAccount => ({ id, provider: 'anthropic', label, is_default: false, key: key(`anthropic.${id}`, `end${id}`), signed_in: null, signing: null, sign_in_command: null, plan: null, spent_usd: 0, created_at: 1, ...more })
const remote = (id: string, more: Partial<RemoteModel> = {}): RemoteModel => ({ id, provider: 'anthropic', name: id.split('/')[1]!, context_length: 200000, most_written: null, price_in: 1, price_out: 5, price_from: 'table', free: false, thinking: [], always_thinks: false, takes: [], chosen: true, ...more })
const provider = (id: string, name: string, more: Partial<ProviderView> = {}): ProviderView => ({ id, name, kind: 'api', program: null, copy: null, downloading: null, keys_at: `https://${id}.test/keys`, note: '', accounts: [], takes_accounts: true, chosen: [], spent_usd: 0, spent_exact: true, ...more })
const vaultOf = (more: Partial<VaultView> = {}, lock: Partial<VaultView['lock']> = {}): VaultView => ({ new_keys_go_to: 'file', where_words: 'It is kept in a file only your user can read.', keys: [], known: [], lock: { set_up: false, by: [], unlocked: true, systemd_possible: false, credential: '', ...lock }, ...more })

let core: FakeCore
let vault: VaultView
let spending: Spending
let providers: ProviderView[]
beforeEach(() => {
  core = new FakeCore(); localStorage.clear(); vi.resetModules()
  const [one, two] = [account('1', 'Personal', { is_default: true, spent_usd: 0.4 }), account('2', 'Work')]
  providers = [provider('gemini', 'Gemini'), provider('anthropic', 'Anthropic', { accounts: [one, two], chosen: [remote('anthropic/claude')], spent_usd: 0.4 })]
  vault = vaultOf({ keys: [one.key!, two.key!, key('email.1', 'word', { label: 'Email password' })] })
  spending = { since: 1_764_547_200_000, until: 1_767_225_600_000, limit_usd: 10, spent_usd: 0.4, exact: true, prices_read_on: '2026-11-21', limits: [], by_model: [{ provider: 'anthropic', model: 'claude', requests: 3, input: 1000, output: 200, cost_usd: 0.4, exact: false, counted: true }] }
  core.reply('GET', /^\/providers$/, () => providers)
  core.reply('GET', /^\/vault$/, () => vault)
  core.reply('GET', /^\/usage$/, () => spending)
  core.reply('GET', /^\/search\/keys$/, () => [{ id: 'brave', name: 'Brave Search', price_usd: 0.005, free: '2,000 a month', keys_at: 'https://brave.test', setting: 'web.brave', on: true, key: null, searches: 0, spent_usd: 0 }])
  core.reply('GET', /\/account\?/, () => ({ provider: 'anthropic', lines: [], note: null }))
})

let at = ''
function Where() { at = useLocation().pathname; return null }
async function show(path = '/providers') {
  const { feature } = await import('@/features/providers')
  const { readProviders } = await import('@/data/providers')
  render(<MemoryRouter initialEntries={[path]}><Where /><Routes><Route path="/providers/*" element={<feature.Page />} /><Route path="*" element={null} /></Routes></MemoryRouter>)
  void readProviders(); await settle(20)
}
const title = () => screen.getByRole('heading', { level: 1 }).textContent
const main = () => document.querySelector<HTMLElement>('.scr__main')!

describe('the Providers screen', () => {
  it('opens at the first provider that has a key', async () => {
    await show()
    expect(title()).toBe('Anthropic')
    expect(at).toBe('/providers')
  })
  it('has a place for each provider, search service, the spending and the keys', async () => {
    await show()
    const items = [...document.querySelectorAll<HTMLElement>('.scr__side [data-item]')].map((i) => i.dataset.item)
    expect(items).toEqual(['Spending', 'Keys', 'Gemini', 'Anthropic', 'Brave Search'])
    fireEvent.click(document.querySelector('[data-item="Brave Search"]')!)
    expect(at).toBe('/providers/search/brave')
    expect(title()).toBe('Brave Search')
  })
  it('makes another account the default', async () => {
    core.reply('PATCH', /\/accounts\/2$/, () => ({}))
    await show()
    fireEvent.click(screen.getByRole('radio', { name: 'Work: the default' })); await settle(20)
    expect(core.last('PATCH', /\/accounts\/2$/).body).toEqual({ default: true })
  })
  it('keeps a key only when there is one, and sends it once', async () => {
    core.reply('POST', /^\/providers\/gemini\/accounts$/, () => account('9', 'Account 1'))
    await show('/providers/gemini')
    fireEvent.click(screen.getByRole('button', { name: 'Add your key' })); await settle(20)
    const dialog = within(screen.getByRole('dialog'))
    expect((dialog.getByRole('button', { name: 'Keep the key' }) as HTMLButtonElement).disabled).toBe(true)
    fireEvent.change(dialog.getByPlaceholderText('Paste the key'), { target: { value: ' made-up ' } })
    fireEvent.click(dialog.getByRole('button', { name: 'Keep the key' })); await settle(20)
    expect(core.all('POST', /gemini\/accounts$/).map((a) => a.body)).toEqual([{ label: null, key: 'made-up' }])
  })
  it('deletes a key only after a yes', async () => {
    core.reply('DELETE', /\/accounts\/2$/, () => ({}))
    await show()
    fireEvent.click(screen.getByLabelText('More for Work')); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: /Delete the key/ })); await settle(20)
    expect(core.all('DELETE', /accounts/)).toHaveLength(0)
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete the key' })); await settle(20)
    expect(core.all('DELETE', /accounts\/2$/)).toHaveLength(1)
  })
  it('chooses models with a switch, and shows more than a hundred and fifty', async () => {
    core.reply('GET', /^\/providers\/anthropic\/models/, () => Array.from({ length: 400 }, (_, i) => remote(`anthropic/m${i}`, { chosen: false })))
    core.reply('PUT', /\/chosen$/, () => ({}))
    await show()
    fireEvent.click(screen.getByRole('button', { name: 'Choose models…' })); await settle(20)
    const dialog = within(screen.getByRole('dialog'))
    fireEvent.change(dialog.getByRole('searchbox'), { target: { value: 'm399' } })
    fireEvent.click(dialog.getByRole('switch', { name: 'm399' })); await settle(20)
    expect(core.last('PUT', /\/chosen$/).body).toEqual({ model: 'anthropic/m399', chosen: true })
  })
  it('says that the limit is near, and that it is reached', async () => {
    spending = { ...spending, spent_usd: 8.5 }
    await show('/providers/spending')
    expect(main().textContent).toContain('$8.50of the $10.00 you set')
    expect(main().textContent).toContain('once its count reaches the limit')
    spending = { ...spending, spent_usd: 10 }
    void (await import('@/data/providers')).readProviders(); await settle(20)
    expect(main().textContent).toContain('The month’s limit is reached')
  })
  it('says at a provider that its own limit is reached, and that free models go on', async () => {
    spending = { ...spending, limits: [{ provider: 'anthropic', usd: 5, spent_usd: 5.2 }] }
    await show('/providers/anthropic')
    expect(main().textContent).toContain('Its own limit for the month is reached')
    expect(main().textContent).toContain('Free models go on')
  })
  it('says why the providers could not be read, and reads them again when asked', async () => {
    core.reply('GET', /^\/providers$/, () => new Refusal(500, 'broken', 'No answer.'))
    await show()
    expect(screen.getByText(/No answer/)).toBeTruthy()
    core.reply('GET', /^\/providers$/, () => providers)
    fireEvent.click(screen.getByRole('button', { name: 'Try again' })); await settle(20)
    expect(title()).toBe('Anthropic')
  })
})

describe('the keys', () => {
  it('are told apart by their accounts, and nothing is shown of a password', async () => {
    await show('/providers/keys')
    const said = [...document.querySelectorAll('.prov-keys li')].map((l) => l.textContent!)
    expect(said[0]).toMatch(/^Anthropic · Personal…end1/)
    expect(said[1]).toMatch(/^Anthropic · Work…end2/)
    expect(said[2]).toMatch(/^Email password/)
    expect(said[2]).not.toContain('word…')
    expect(main().innerHTML).not.toContain('…word')
  })
  it('open first when they are locked, and are unlocked with the passphrase', async () => {
    vault = vaultOf({}, { set_up: true, by: ['passphrase'], unlocked: false })
    core.reply('POST', /^\/vault\/unlock$/, () => vaultOf({}, { set_up: true, by: ['passphrase'] }))
    await show()
    expect(title()).toBe('Keys')
    fireEvent.change(screen.getByLabelText('The passphrase'), { target: { value: 'made up words here' } })
    fireEvent.click(screen.getByRole('button', { name: 'Unlock' })); await settle(20)
    expect(core.last('POST', /unlock$/).body).toEqual({ passphrase: 'made up words here' })
    expect(screen.queryByRole('button', { name: 'Unlock' })).toBeNull()
  })
  it('are locked only with the same twelve characters twice', async () => {
    core.reply('PUT', /^\/vault\/passphrase$/, () => vaultOf({}, { set_up: true, by: ['passphrase'] }))
    await show('/providers/keys')
    fireEvent.click(screen.getByRole('button', { name: 'Lock with a passphrase…' })); await settle(20)
    const dialog = within(screen.getByRole('dialog')), lock = () => dialog.getByRole('button', { name: 'Lock the keys' }) as HTMLButtonElement
    const [first, again] = [dialog.getByLabelText(/^The passphrase/), dialog.getByLabelText(/^Once more/)]
    fireEvent.change(first, { target: { value: 'short' } }); fireEvent.change(again, { target: { value: 'short' } })
    expect(lock().disabled).toBe(true)
    fireEvent.change(first, { target: { value: 'four made up words' } }); fireEvent.change(again, { target: { value: 'four made up word' } })
    expect(lock().disabled).toBe(true)
    expect(dialog.getByText('It is not the same.')).toBeTruthy()
    fireEvent.change(again, { target: { value: 'four made up words' } })
    fireEvent.click(lock()); await settle(20)
    expect(core.last('PUT', /passphrase$/).body).toEqual({ passphrase: 'four made up words' })
  })
})
