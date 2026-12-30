/* Model servers of the person's own: how they stand in Providers, how one is added, changed and removed, what is said of
   where they are, and that their models are in every list of models. */
import { beforeAll, beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router'
import { look } from '@/data/core'
import { useLocal } from '@/data/local-models'
import { firstModel, useModelChoices } from '@/data/model-choices'
import { ownParts, startOwnServers, useOwnServers, type OwnModel, type OwnServer } from '@/data/own-servers'
import { chosenModels, costsMoney, leavesHome, modelName, priceOf, useProviders, type ProviderView, type RemoteModel } from '@/data/providers'
import { startSessions, useReal, type CoreSession, type SessionDetail } from '@/data/real-sessions'
import { seesOf } from '@/data/sight'
import { useToasts } from '@/data/toasts'
import { OwnServerDetails, OwnServerMain, OwnServersGroup } from '@/features/providers/own-server'
import { goesTo } from '@/features/sessions/controls'
import { Sessions } from '@/features/sessions'
import { FakeCore, LATER, Refusal, settle } from './fake-core'

let core: FakeCore
const model = (server: OwnServer | { id: string; name: string }, name: string, facts: Partial<RemoteModel> = {}, more: Partial<OwnModel> = {}): OwnModel => ({
  name, said: { context_length: null, images: null, thinks: null }, most_context: null, ...more,
  facts: { id: `own/${server.id}/${name}`, provider: 'own', name, context_length: 32768, most_written: null, price_in: null, price_out: null, price_from: 'own', free: true, thinking: [], always_thinks: false, takes: [], chosen: true, note: null, place: 'here', server: server.name, unknown: [], ...facts },
})
const server = (id: string, name: string, more: Partial<OwnServer> = {}, models: string[] = ['qwen3:8b']): OwnServer => ({
  id, name, address: 'http://127.0.0.1:11434/v1', kind: 'ollama', kind_name: 'Ollama', place: 'here', key: null, unencrypted: false, state: 'ready', problem: null,
  models: models.map((m) => model({ id, name }, m, { place: more.place ?? 'here' })), looked_at: Date.now(), created_at: 1, ...more,
})
const paid: ProviderView = {
  id: 'openrouter', name: 'OpenRouter', kind: 'api', program: null, copy: null, downloading: null, keys_at: '', note: '', accounts: [], takes_accounts: true, spent_usd: 0, spent_exact: true,
  chosen: [{ ...model({ id: 'x', name: 'x' }, 'x').facts, id: 'openrouter/big', provider: 'openrouter', name: 'Big', price_from: 'provider', free: false, price_in: 1, price_out: 2, server: null, place: 'elsewhere' }],
}
let all: OwnServer[] = []
const have = (...servers: OwnServer[]) => { all = servers; useOwnServers.setState({ servers, error: null }) }

let where = ''
const Where = () => { where = useLocation().pathname; return null }
/** The parts as the Providers screen puts them together. */
function Providers() {
  const at = useLocation().pathname.replace(/^\/providers\/?/, '')
  const id = at.replace(/^own\/?/, '')
  return <><Where /><nav><OwnServersGroup at={at} /></nav><OwnServerMain key={id} id={id} /><OwnServerDetails id={id} /></>
}
const show = async (at: string) => {
  render(<MemoryRouter initialEntries={[at]}><Routes><Route path="/providers/*" element={<Providers />} /><Route path="*" element={<Where />} /></Routes></MemoryRouter>)
  await settle(20)
}
const press = async (el: Element) => { await act(async () => { fireEvent.pointerDown(el); fireEvent.mouseDown(el); fireEvent.click(el) }); await settle(20) }
const type = (label: string | RegExp, value: string) => fireEvent.change(within(screen.getByRole('dialog')).getByLabelText(label), { target: { value } })
const inDialog = () => within(screen.getByRole('dialog'))
const last = () => useToasts.getState().toasts.at(-1)?.text

beforeAll(() => { core = new FakeCore(); core.reply('GET', /^\/own-servers$/, () => all); return look().then(() => { startOwnServers(); startSessions() }) })
beforeEach(() => {
  core = new FakeCore()
  core.reply('GET', /^\/own-servers$/, () => all)
  core.reply('POST', /^\/own-servers\/where$/, (body) => {
    const { address } = body as { address: string }
    if (address.startsWith('nowhere')) return new Refusal(502, 'network', 'There is no computer called nowhere.')
    const place = address.includes('example.com') ? 'elsewhere' : address.includes('192.168') ? 'home' : 'here'
    return { address: `http://${address.replace(/^https?:\/\//, '')}`, place, unencrypted: place === 'elsewhere' && !address.startsWith('https:') }
  })
  have()
  useProviders.setState({ providers: [], error: null })
  useLocal.setState({ list: null })
})

describe('their models', () => {
  it('are in every list of models, and cost nothing', () => {
    have(server('office', 'Office'), server('gpu', 'Rented', { place: 'elsewhere' }, ['org/model:7b']))
    useProviders.setState({ providers: [paid] })
    expect(chosenModels([paid]).map((m) => m.id)).toEqual(['own/office/qwen3:8b', 'own/gpu/org/model:7b', 'openrouter/big'])
    let choices: ReturnType<typeof useModelChoices> = []
    function Choices() { choices = useModelChoices(); return null }
    render(<Choices />)
    expect(choices.map((c) => [c.group, c.label])).toEqual([['Your server Office', 'qwen3:8b'], ['Your server Rented', 'org/model:7b'], ['At OpenRouter', 'Big']])
    // One turned off is in none.
    act(() => have(server('office', 'Office', { models: [model({ id: 'office', name: 'Office' }, 'qwen3:8b', { chosen: false })] })))
    expect(choices.map((c) => c.value)).toEqual(['openrouter/big'])
    expect([costsMoney('own/office/qwen3:8b'), costsMoney('openrouter/big'), costsMoney('small')]).toEqual([false, true, false])
    expect(priceOf(model({ id: 'office', name: 'Office' }, 'a').facts)).toBe('costs nothing')
    expect(ownParts('own/gpu/org/model:7b')).toEqual({ server: 'gpu', name: 'org/model:7b' })
    expect(modelName('own/gone/org/model:7b')).toBe('org/model:7b')
  })

  it('begin a session where none is on this computer, one that answers first', () => {
    useProviders.setState({ providers: [paid] })
    have(server('office', 'Office', { state: 'silent' }), server('gpu', 'Rented'))
    expect(firstModel()).toBe('own/gpu/qwen3:8b')
    have(server('office', 'Office', { state: 'silent' }))
    expect(firstModel()).toBe('openrouter/big')
    useProviders.setState({ providers: [] })
    expect(firstModel()).toBe('own/office/qwen3:8b')
  })

  it('are said to stay at home only where they do', () => {
    have(server('a', 'Desk'), server('b', 'Den', { place: 'home' }), server('c', 'Rented', { place: 'elsewhere' }),
      server('d', 'Mixed', { models: [model({ id: 'd', name: 'Mixed' }, 'big-cloud', { place: 'elsewhere' })] }))
    expect(goesTo('own/a/qwen3:8b')).toContain('on this computer')
    expect(goesTo('own/b/qwen3:8b')).toContain('stays on your home network')
    expect(goesTo('own/c/qwen3:8b')).toContain('what you write is sent there')
    // A model of Ollama's cloud leaves the house, whatever computer is asked.
    expect([leavesHome('own/d/big-cloud'), leavesHome('own/a/qwen3:8b'), leavesHome('own/gone/x'), leavesHome('small')]).toEqual([true, false, true, false])
  })

  it('may take pictures, take none, or not be known to', () => {
    const s = { id: 'a', name: 'Desk' }
    have(server('a', 'Desk', { models: [model(s, 'sees', { takes: ['images'] }), model(s, 'blind'), model(s, 'who-knows', { unknown: ['images'] })] }))
    expect(['sees', 'blind', 'who-knows'].map((m) => seesOf(`own/a/${m}`, []))).toEqual([true, false, null])
  })
})

describe('in a session', () => {
  const detail = (m: string): SessionDetail => ({ session: { id: 'a', title: 'A', model: m, thinking: 'off', created_at: 1, updated_at: 1, messages: 0 } as CoreSession, messages: [], instructions: '', answering: false, thinking_choices: ['on'], summaries: [], context: { used: 0, limit: 1000, compact_at: 900, auto: true }, tasks: [], changes: [], tools_told: null } as unknown as SessionDetail)
  const open = async (m: string) => {
    core.reply('GET', /^\/sessions$/, () => [detail(m).session])
    core.reply('GET', /^\/sessions\/a$/, () => detail(m))
    core.reply('GET', /artifacts$/, () => [])
    useReal.setState({ list: [detail(m).session], open: {}, groups: [] })
    render(<MemoryRouter initialEntries={['/sessions/a']}><Routes><Route path="/sessions/*" element={<Sessions />} /></Routes></MemoryRouter>)
    await settle(20)
  }
  it('stand in the menu of models under a name of their own', async () => {
    have(server('office', 'Office'), server('gpu', 'Rented', { place: 'elsewhere' }, ['big']))
    useProviders.setState({ providers: [paid] })
    await open('own/office/qwen3:8b')
    await press(screen.getAllByRole('button', { name: /qwen3:8b/ })[0])
    const menu = await screen.findByRole('menu')
    expect(within(menu).getByText('On your own servers')).toBeTruthy()
    expect(within(menu).getAllByRole('menuitemcheckbox').map((i) => i.textContent)).toEqual(['qwen3:8bOffice', 'bigRented · leaves your home', 'BigOpenRouter'])
    core.reply('PATCH', /^\/sessions\/a$/, () => detail('own/gpu/big').session)
    await press(within(menu).getByText('big'))
    expect(core.last('PATCH', /^\/sessions\/a$/).body).toEqual({ model: 'own/gpu/big' })
  })
  it('say why they cannot answer', async () => {
    have(server('office', 'Office', { state: 'silent', problem: 'Nothing answers at http://127.0.0.1:11434. Is Ollama running?' }))
    await open('own/office/qwen3:8b')
    expect(screen.getByText(/Nothing answers at/)).toBeTruthy()
    act(() => have())
    expect(screen.getByText(/is not in Demido any more/)).toBeTruthy()
    act(() => have(server('office', 'Office', {}, ['other'])))
    expect(screen.getByText(/“Office” does not offer it any more/)).toBeTruthy()
  })
})

describe('adding one', () => {
  it('says where the address leads before a key is typed, and opens what was added', async () => {
    await show('/providers/own')
    expect(screen.getByText('Use the models you run yourself')).toBeTruthy()
    await press(screen.getByRole('button', { name: 'Add a server' }))
    await press(inDialog().getByRole('button', { name: 'Ollama' }))
    expect((inDialog().getByLabelText('Address') as HTMLInputElement).value).toBe('127.0.0.1:11434')
    await waitFor(() => expect(inDialog().getByText('On this computer: what you say to its models stays here.')).toBeTruthy())
    type('Address', '192.168.1.9:1234/v1')
    await waitFor(() => expect(inDialog().getByText('On your home network: what you say to its models stays at home.')).toBeTruthy())
    type('Address', 'nowhere:1')
    await waitFor(() => expect(inDialog().getByText('There is no computer called nowhere.')).toBeTruthy())

    type('Address', ' 192.168.1.9:1234 ')
    core.reply('POST', /^\/own-servers$/, () => new Refusal(502, 'network', 'Nothing answers at http://192.168.1.9:1234.'))
    await press(inDialog().getByRole('button', { name: 'Add it' }))
    expect(inDialog().getByRole('alert').textContent).toContain('Nothing answers at')
    // What was wrong is not said of another address.
    type('Address', '192.168.1.9:11434')
    expect(inDialog().queryByRole('alert')).toBeNull()

    const added = server('den', 'Den', { place: 'home' })
    core.reply('POST', /^\/own-servers$/, () => { all = [added]; return added })
    type('Name', ' Den ')
    await press(inDialog().getByRole('button', { name: 'Add it' }))
    expect(core.last('POST', /^\/own-servers$/).body).toEqual({ address: '192.168.1.9:11434', name: 'Den', key: null, unencrypted_ok: false })
    expect(where).toBe('/providers/own/den')
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(screen.getByRole('heading', { name: 'Den' })).toBeTruthy()
    expect(last()).toBe('Den is added, with 1 model.')
  })

  it('sends a key over the internet in the clear only with a yes', async () => {
    await show('/providers/own')
    await press(screen.getByRole('button', { name: 'Add a server' }))
    type('Address', 'http://gpu.example.com')
    await waitFor(() => expect(inDialog().getByText(/anyone on the way could read everything you say/)).toBeTruthy())
    const add = () => inDialog().getByRole<HTMLButtonElement>('button', { name: 'Add it' })
    expect(add().disabled).toBe(false)
    type('Key', 'a-key-not-real')
    expect(inDialog().getByText(/could read the key, and everything you say/)).toBeTruthy()
    expect(add().disabled).toBe(true)
    await press(inDialog().getByRole('switch', { name: 'Send the key even so' }))
    core.reply('POST', /^\/own-servers$/, () => LATER)
    await press(add())
    expect(core.last('POST', /^\/own-servers$/).body).toMatchObject({ key: 'a-key-not-real', unencrypted_ok: true })
    expect(inDialog().getByRole<HTMLButtonElement>('button', { name: 'Asking it…' }).disabled).toBe(true)
    // Closed while it is asked: said all the same when it fails.
    await press(inDialog().getByRole('button', { name: 'Cancel' }))
    await core.last('POST', /^\/own-servers$/).answer({ error: { code: 'invalid', message: 'It did not accept the key.' } }, 422)
    expect(last()).toBe('The server was not added. It did not accept the key.')
  })
})

describe('one server', () => {
  it('are shown where none is named: never the words for somebody who has none', async () => {
    have(server('office', 'Office'), server('gpu', 'Rented', { place: 'elsewhere' }))
    await show('/providers/own')
    expect(where).toBe('/providers/own/office')
    expect(screen.queryByText('Use the models you run yourself')).toBeNull()
  })

  it('says what is known of its models and what is not, and takes down what the person says', async () => {
    const s = { id: 'office', name: 'Office' }
    have(server('office', 'Office', {}, []))
    expect(all[0].models).toEqual([])
    have({ ...all[0], models: [
      model(s, 'qwen3:8b', { context_length: 4096, thinking: ['on'] }, { most_context: 40960 }),
      model(s, 'gpt-oss', { context_length: null, thinking: ['low', 'high'], always_thinks: true, takes: ['images'], unknown: ['context'] }),
      model(s, 'old', { chosen: false, unknown: ['context', 'images', 'thinking'], context_length: null }),
    ] })
    await show('/providers/own/office')
    expect(screen.getByText('holds 4k of the 41k it could · can think first')).toBeTruthy()
    expect(screen.getByText('always thinks first · takes pictures')).toBeTruthy()
    expect(screen.getByText('Not known: how much it holds, whether it takes pictures, whether it thinks first.')).toBeTruthy()
    // Little room is said once, with what to do about it in this program.
    expect(screen.getByText(/qwen3:8b is given little room here.*OLLAMA_CONTEXT_LENGTH/)).toBeTruthy()

    core.reply('PUT', /^\/own-servers\/office\/models$/, (body) => {
      const { model: name, chosen, said } = body as { model: string; chosen?: boolean; said?: OwnModel['said'] }
      const now = { ...all[0], models: all[0].models.map((m) => (m.name === name ? { ...m, said: said ?? m.said, facts: { ...m.facts, chosen: chosen ?? m.facts.chosen } } : m)) }
      all = [now]
      return now
    })
    await press(screen.getByRole('switch', { name: 'Sessions may use old' }))
    expect(core.last('PUT', /models$/).body).toEqual({ model: 'old', chosen: true })
    expect(screen.getByRole<HTMLInputElement>('switch', { name: 'Sessions may use old' }).checked).toBe(true)

    await press(screen.getByRole('button', { name: 'Say what old can do' }))
    expect(inDialog().getAllByText('The server does not say.')).toHaveLength(2)
    type('How many tokens a conversation may hold', '16384')
    await press(within(inDialog().getByRole('radiogroup', { name: 'Takes pictures' })).getByLabelText('No'))
    await press(inDialog().getByRole('button', { name: 'Save' }))
    expect(core.last('PUT', /models$/).body).toEqual({ model: 'old', said: { context_length: 16384, images: false, thinks: null } })
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('says how it stands, and is looked at again', async () => {
    const silent = server('office', 'Office', { state: 'silent', problem: 'Nothing answers at http://127.0.0.1:11434. Is Ollama running?' })
    have(silent)
    await show('/providers/own/office')
    expect(screen.getByText('Does not answer')).toBeTruthy()
    expect(screen.getByText(/Is Ollama running\? Last answered/)).toBeTruthy()
    core.reply('POST', /^\/own-servers\/office\/look$/, () => { all = [server('office', 'Office')]; return all[0] })
    await press(screen.getByRole('button', { name: 'Look again' }))
    expect(screen.queryByText(/Is Ollama running/)).toBeNull()
    expect(screen.getByText('1 model · on this computer')).toBeTruthy()
    // What Demido found by itself comes as news.
    all = [server('office', 'Office', {}, ['a', 'b'])]
    act(() => core.news.tells('provider.own.looked', 'office'))
    await settle(20)
    expect(screen.getByText('2 models · on this computer')).toBeTruthy()
  })

  it('is changed by what was changed only', async () => {
    const key = { name: 'own.office', label: '', kept_in: 'keyring' as const, ends_with: '7f3a', added_at: 1 }
    have(server('office', 'Office', { key }))
    await show('/providers/own/office')
    core.reply('PATCH', /^\/own-servers\/office$/, (body) => { all = [{ ...all[0], name: (body as { name?: string }).name ?? all[0].name }]; return all[0] })
    await press(screen.getByRole('button', { name: 'Change…' }))
    expect(inDialog().getByPlaceholderText('…7f3a is kept')).toBeTruthy()
    type('Name', 'Work')
    await press(inDialog().getByRole('button', { name: 'Save' }))
    expect(core.last('PATCH', /office$/).body).toEqual({ name: 'Work', unencrypted_ok: false })
    expect(screen.getByRole('heading', { name: 'Work' })).toBeTruthy()
    await press(screen.getByRole('button', { name: 'Change…' }))
    await press(inDialog().getByRole('switch', { name: /needs no key any more/ }))
    await press(inDialog().getByRole('button', { name: 'Save' }))
    expect(core.last('PATCH', /office$/).body).toEqual({ key: '', unencrypted_ok: false })
    // One whose name leads to the internet now: saving its address again says that is right.
    act(() => have(server('office', 'Work', { state: 'moved', problem: 'It leads to the internet now.' })))
    await press(screen.getByRole('button', { name: 'Look at its address…' }))
    await press(inDialog().getByRole('button', { name: 'Save' }))
    expect(core.last('PATCH', /office$/).body).toEqual({ address: 'http://127.0.0.1:11434/v1', unencrypted_ok: false })
  })

  it('is removed after a question, and its page with it', async () => {
    have(server('office', 'Office'))
    await show('/providers/own/office')
    core.reply('DELETE', /^\/own-servers\/office$/, () => { const gone = all[0]; all = []; return gone })
    await press(within(screen.getByRole('navigation')).getByRole('button', { name: 'More for Office' }))
    await press(await screen.findByRole('menuitem', { name: 'Remove…' }))
    expect(inDialog().getByText(/Nothing changes at the server itself/)).toBeTruthy()
    expect(core.all('DELETE', /./)).toHaveLength(0)
    await press(inDialog().getByRole('button', { name: 'Remove it' }))
    expect(where).toBe('/providers')
    expect(useOwnServers.getState().servers).toEqual([])
    expect(screen.queryByRole('button', { name: 'More for Office' })).toBeNull()
  })
})
