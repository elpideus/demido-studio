/* Models: those on this computer, those on Hugging Face, what is coming, and what is said of each. */
// @ts-expect-error The window has no use for Node's types; this test reads a style as it is written.
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router'
import { FakeCore, Refusal, settle } from './fake-core'
import type { Download, HubDetail, HubModel } from '@/data/hub'
import type { LocalModel, ModelList } from '@/data/local-models'

const GB = 1024 ** 3
const setup = { chosen: 'auto', experts_in_memory: false, why: '', experts: null, cache_mib: null, own_cache: false, experts_mb: null, memory_mb: 32000, ffn_layers: null, ffn_in_memory: false, layers: 32 } as const
const model = (id: string, more: Partial<LocalModel> = {}): LocalModel => ({ id, file: `${id}.gguf`, size: 4 * GB, state: 'unloaded', context_length: null, needs_mb: null, context: 8192, own_context: false, idle_for_s: null, unloads_in_s: null, loads_in_ms: null, tokens_per_second: null, thinking: null, takes: null, tried: null, setup: { ...setup }, ...more })
const listOf = (models: LocalModel[], runtime: string | null = 'llama.cpp'): ModelList => ({ folder: '/home/me/models', models, engine: { running: false, runtime, context: 8192, automatic: true, margin_mb: 900, idle_unload_min: 5 } })
const machine = { card_mb: 12288, ram_mb: 32000, margin_mb: 900, context: 8192 }
const found = (id: string, more: Partial<HubModel> = {}): HubModel => ({ id, author: id.split('/')[0]!, downloads: 1200, likes: 3, trending: 1, updated: '2026-12-04', params: 7.2e9, architecture: 'llama', context_length: 131072, licence: 'mit', gated: false, takes: [], does: ['tools'], usual_size: 4 * GB, fits: 'fits', ...more })
const detail = (m: HubModel, more: Partial<HubDetail> = {}): HubDetail => ({
  place: 'huggingface', model: m, revision: 'abcdef0123456789', vision_part: null, others: [], card: 'A **card**.', page: `https://huggingface.co/${m.id}`, machine,
  quants: [
    { name: 'Q8_0', files: [{ path: 'a-Q8_0.gguf', size: 7 * GB, sha256: null }], size: 7 * GB, needs_mb: 9700, fits: 'fits', recommended: true, on_disk: false, local_id: 'a-Q8_0' },
    { name: 'F16', files: [{ path: 'a-F16.gguf', size: 14 * GB, sha256: null }], size: 14 * GB, needs_mb: 40000, fits: 'no', recommended: false, on_disk: false, local_id: 'a-F16' },
  ], ...more,
})
const download = (more: Partial<Download> = {}): Download => ({ id: 'd1', repo: 'maker/Good-7B-GGUF', quant: 'Q8_0', local_id: 'Good-7B-Q8_0', files: ['a'], total: 10 * GB, done: 4 * GB, state: 'downloading', problem: null, started_at: 1, place: 'huggingface', from: 'https://huggingface.co/maker/Good-7B-GGUF', checksum: true, per_second: null, again_at: null, folder: '/home/me/models', part_for: null, replaces: null, ...more })

let core: FakeCore
let list: ModelList
beforeEach(() => {
  core = new FakeCore(); localStorage.clear(); vi.resetModules()
  list = listOf([model('Slow-3B-Q4_K_M'), model('Best-7B-Instruct-Q5_K_M', { tried: { ask: 'whether', ask_next: 'still', asks: { whether: [12, 13] }, asks_next: { still: [11, 13] }, tried_at: 1, took_ms: 60000, runtime: 'b1' } })])
  core.reply('GET', /^\/models$/, () => list)
  core.reply('GET', /^\/hub\/downloads$/, () => [])
  core.reply('GET', /^\/models\/.+\/settings$/, (_, path) => { const none = { sent: {}, in_effect: { temperature: 0.8 }, from: 'runtime' }; return { model: path.split('/')[2], thinking: none, plain: none, maker: null, in_file: {}, runtime: { temperature: 0.8 }, yours: { thinking: {}, plain: {} } } })
  core.reply('GET', /^\/pictures\/seers/, () => ({ seers: [], chosen: null, offer: null }))
})

let at = ''
function Where() { const l = useLocation(); at = l.pathname + l.search; return null }
async function show(path = '/models') {
  const { feature } = await import('@/features/models')
  const { readLocal } = await import('@/data/local-models')
  const { readDownloads } = await import('@/data/hub')
  render(<MemoryRouter initialEntries={[path]}><Where /><Routes><Route path="/models/*" element={<feature.Page />} /><Route path="*" element={null} /></Routes></MemoryRouter>)
  void readLocal(); void readDownloads(); await settle(20)
}
const rows = () => [...document.querySelectorAll<HTMLElement>('.scr__side .d-row')].map((r) => r.dataset.item)
const place = (name: string) => fireEvent.click(document.querySelector<HTMLElement>(`.d-place[data-item="${name}"]`)!)
const title = () => screen.getByRole('heading', { level: 1 }).textContent

describe('the words said of a model', () => {
  it('part its name from the size it is packed to', async () => {
    const { nameOf } = await import('@/data/model-names')
    expect(nameOf('Lumen-7B-Instruct-Q5_K_M')).toEqual({ name: 'Lumen-7B-Instruct', pack: 'Q5_K_M' })
    expect(nameOf('Tiny.IQ4_XS')).toEqual({ name: 'Tiny', pack: 'IQ4_XS' })
    expect(nameOf('日本語-7B-BF16')).toEqual({ name: '日本語-7B', pack: 'BF16' })
    expect(nameOf('Something-of-mine')).toEqual({ name: 'Something-of-mine', pack: null })
    expect(nameOf('Q4_K_M')).toEqual({ name: 'Q4_K_M', pack: null })
  })
  it('name the runtime without saying its build twice', async () => {
    const { runtimeName } = await import('@/features/models/words')
    expect(runtimeName('llama.cpp b12400 (Vulkan) (b12400)')).toBe('llama.cpp b12400 (Vulkan)')
    expect(runtimeName('llama.cpp b12400 (Vulkan)')).toBe('llama.cpp b12400 (Vulkan)')
    expect(runtimeName('llama.cpp')).toBe('llama.cpp')
  })
  it('say how fast a download comes only once that is known, and how long the rest takes', async () => {
    const { leftOf, took } = await import('@/features/models/words')
    const { howItGoes } = await import('@/features/models/downloads')
    expect(howItGoes(download())).toBe('4.0 GB of 10 GB')
    expect(howItGoes(download({ per_second: GB / 100 }))).toBe('4.0 GB of 10 GB · 10 MB/s · about 10 min left')
    expect(howItGoes(download({ again_at: new Date(2026, 11, 30, 9, 5).getTime() }))).toBe('4.0 GB of 10 GB · the connection broke, tried again at 09:05')
    expect(howItGoes(download({ state: 'failed', problem: 'It is no longer there.' }))).toBe('It is no longer there.')
    expect(howItGoes(download({ state: 'done', checksum: false }))).toBe('Downloaded; no checksum was given to compare it with · 10 GB')
    expect(howItGoes(download({ state: 'paused', replaces: 'Good-7B' }))).toBe('Newer version · Paused · 4.0 GB of 10 GB')
    expect([800, 12_400, 200_000].map(took)).toEqual(['0.8 s', '12 s', '3 min'])
    expect(leftOf(1000, 100)).toBe('less than a minute left')
    expect(leftOf(60_000, 100)).toBe('about 10 min left')
    expect(leftOf(1_080_000, 100)).toBe('about 3 h left')
  })
  it('read a place from an address, with names that are not plain letters', async () => {
    const { placeOf } = await import('@/features/models')
    expect(placeOf('/models')).toEqual({ view: 'here', id: null })
    expect(placeOf('/models/all/sakura-jp/Kotoba-7B-%E6%97%A5%E6%9C%AC-GGUF')).toEqual({ view: 'all', id: 'sakura-jp/Kotoba-7B-日本-GGUF' })
    expect(placeOf('/models/here/100%25')).toEqual({ view: 'here', id: '100%' })
    expect(placeOf('/models/here/100%')).toEqual({ view: 'here', id: '100%' })
    expect(placeOf('/models/downloads/x')).toEqual({ view: 'downloads', id: null })
    expect(placeOf('/models/programs')).toEqual({ view: 'programs', id: null })
  })
})

describe('the models on this computer', () => {
  it('come with the best at tools first, and the first is open', async () => {
    await show()
    expect(rows()).toEqual(['Best-7B-Instruct-Q5_K_M', 'Slow-3B-Q4_K_M'])
    expect(title()).toBe('Best-7B-Instruct')
    expect(screen.getByText('Right in 23 of 26 requests', { selector: '.d-setting__label *' })).toBeTruthy()
  })
  it('open by the address sessions use', async () => {
    await show('/models?model=Slow-3B-Q4_K_M')
    expect(at).toBe('/models/here/Slow-3B-Q4_K_M')
    expect(title()).toBe('Slow-3B')
  })
  it('are found by words, and Hugging Face is offered for the same words', async () => {
    core.reply('GET', /^\/hub\/models\?/, () => ({ models: [], next: null, machine }))
    await show()
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'slow q4' } })
    expect(rows()).toEqual(['Slow-3B-Q4_K_M'])
    place('Search Hugging Face for “slow q4”'); await settle(450)
    expect(core.last('GET', /^\/hub\/models\?/).path).toContain('q=slow+q4')
  })
  it('are kept when there is nothing of that name', async () => {
    await show('/models/here/Gone-1B')
    expect(screen.getByText('It is not here now')).toBeTruthy()
    expect(rows()).toHaveLength(2)
  })
  it('are deleted only after a yes, and from a folder of the person only what Demido put there', async () => {
    list = listOf([model('Mine-3B-Q4_K_M', { folder: '/mnt/disk/models' }), model('Own-3B-Q4_K_M'), model('Moved-3B-Q4_K_M', { folder: '/mnt/disk/models', deletable: true })])
    const gone = vi.fn(() => ({}))
    core.reply('DELETE', /^\/models\//, gone)
    await show('/models/here/Mine-3B-Q4_K_M')
    fireEvent.click(screen.getByLabelText('What to do with “Mine-3B”')); await settle(20)
    expect(screen.getByRole('menuitem', { name: /Delete/ }).getAttribute('aria-disabled')).toBe('true')
    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' }); await settle(20)
    fireEvent.click(document.querySelector('[data-item="Own-3B-Q4_K_M"]')!); await settle(20)
    fireEvent.click(screen.getByLabelText('What to do with “Own-3B”')); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: /Delete/ })); await settle(20)
    expect(gone).not.toHaveBeenCalled()
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: /^Delete/ })); await settle(20)
    expect(gone).toHaveBeenCalledTimes(1)
    fireEvent.click(document.querySelector('[data-item="Moved-3B-Q4_K_M"]')!); await settle(20)
    fireEvent.click(screen.getByLabelText('What to do with “Moved-3B”')); await settle(20)
    expect(screen.getByRole('menuitem', { name: /Delete/ }).getAttribute('aria-disabled')).not.toBe('true')
  })
  it('are not said to fit when the file is far too small to be one', async () => {
    list = listOf([model('Broken-3B', { size: 18 }), model('Whole-3B')])
    const { fitsHere } = await import('@/features/models/parts')
    expect(fitsHere(list.models[0]!, 12, 900)).toEqual({ yes: false, words: 'not a whole model' })
    expect(fitsHere(list.models[1]!, 12, 900).yes).toBe(true)
    await show()
    expect(screen.getByText(/too small to be a model/)).toBeTruthy()
  })
  it('cannot be loaded without a runtime, and the way to one is shown', async () => {
    list = listOf([model('Own-3B-Q4_K_M')], null)
    await show()
    expect((screen.getByRole('button', { name: 'Load' }) as HTMLButtonElement).disabled).toBe(true)
    fireEvent.click(screen.getByRole('button', { name: 'See the runtime' }))
    expect(at).toBe('/models/runtime')
  })
  it('say what is there when there are none', async () => {
    list = listOf([])
    await show()
    expect(screen.getByText('No models yet')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Find a first one' }))
    expect(at).toBe('/models/fits')
  })
  it('say why they could not be read, and are read again when asked', async () => {
    core.reply('GET', /^\/models$/, () => new Refusal(500, 'broken', 'The disk is gone.'))
    await show()
    expect(screen.getByText(/The disk is gone/)).toBeTruthy()
    core.reply('GET', /^\/models$/, () => list)
    fireEvent.click(screen.getByRole('button', { name: 'Try again' })); await settle(20)
    expect(rows()).toHaveLength(2)
  })
})

describe('the models on Hugging Face', () => {
  const many = [found('maker/Good-7B-GGUF'), found('other/Next-3B-GGUF')]
  beforeEach(() => {
    core.reply('GET', /^\/hub\/models\?/, () => ({ models: many, next: null, machine }))
    core.reply('GET', /^\/hub\/models\/maker/, () => detail(many[0]!))
    core.reply('GET', /^\/hub\/models\/other/, () => detail(many[1]!))
  })
  it('are only those that fit, where that is asked, and the first is open without the address changing', async () => {
    await show('/models/fits'); await settle(20)
    expect(core.last('GET', /^\/hub\/models\?/).path).toContain('fits=true')
    expect(rows()).toEqual(['Good-7B', 'Next-3B'])
    expect(title()).toBe('Good-7B')
    expect(at).toBe('/models/fits')
  })
  it('are asked for once for a word, not for each letter', async () => {
    await show('/models/all'); await settle(20)
    const before = core.all('GET', /^\/hub\/models\?/).length
    for (const q of ['g', 'go', 'goo', 'good']) { fireEvent.change(screen.getByRole('searchbox'), { target: { value: q } }); await settle(20) }
    await settle(450)
    const asked = core.all('GET', /^\/hub\/models\?/).slice(before)
    expect(asked).toHaveLength(1)
    expect(asked[0]!.path).toContain('q=good')
  })
  it('are downloaded in the size chosen', async () => {
    core.reply('POST', /^\/hub\/downloads$/, () => download())
    await show('/models/all/maker/Good-7B-GGUF'); await settle(20)
    const size = [...document.querySelectorAll<HTMLElement>('.mdl-size')].find((s) => s.textContent!.includes('F16'))!
    expect(size.textContent).toContain('Too big for this computer')
    fireEvent.click(within(size).getByRole('button', { name: 'Download' })); await settle(20)
    expect(core.last('POST', /^\/hub\/downloads$/).body).toMatchObject({ repo: 'maker/Good-7B-GGUF', quant: 'F16' })
  })
  it('wait for a token where their maker asks for terms', async () => {
    core.reply('GET', /^\/hub\/token$/, () => null)
    core.reply('GET', /^\/hub\/models\/maker/, () => detail(found('maker/Good-7B-GGUF', { gated: true })))
    await show('/models/all/maker/Good-7B-GGUF'); await settle(40)
    expect(screen.getAllByRole('button', { name: /^Download( ·|$)/ }).every((b) => (b as HTMLButtonElement).disabled)).toBe(true)
    fireEvent.click(screen.getByRole('button', { name: 'Add your token…' })); await settle(20)
    expect(screen.getByRole('dialog').textContent).toContain('Hugging Face token')
  })
})

describe('the downloads', () => {
  const two = () => [download(), download({ id: 'd2', local_id: 'Later-3B-Q4_K_M', state: 'waiting', done: 0, started_at: 2 })]
  it('show how far each is, wherever one is in Models, and are paused and gone on with', async () => {
    core.reply('GET', /^\/hub\/downloads$/, two)
    core.reply('PUT', /^\/hub\/downloads\/d1$/, () => [download({ state: 'paused' }), { ...two()[1]!, state: 'downloading' }])
    await show()
    expect(rows().slice(0, 2)).toEqual(['Good-7B', 'Later-3B'])
    expect(document.querySelector('[data-item="Downloads"] .d-count')!.textContent).toBe('2')
    place('Downloads'); await settle(20)
    expect(screen.getByRole('meter', { name: 'How far Good-7B is' }).getAttribute('aria-valuenow')).toBe('40')
    fireEvent.click(screen.getAllByRole('button', { name: /^Pause/ })[0]!); await settle(20)
    expect(core.last('PUT', /^\/hub\/downloads\/d1$/).body).toEqual({ paused: true })
    fireEvent.click(screen.getByRole('button', { name: /^Go on/ })); await settle(20)
    expect(core.last('PUT', /^\/hub\/downloads\/d1$/).body).toEqual({ paused: false })
  })
  it('change places from their menu, and the first cannot go up', async () => {
    core.reply('GET', /^\/hub\/downloads$/, two)
    core.reply('PUT', /^\/hub\/downloads\/d2$/, () => [two()[1]!, two()[0]!])
    await show('/models/downloads')
    fireEvent.click(screen.getByLabelText('More for Later-3B')); await settle(20)
    expect(screen.getByRole('menuitem', { name: 'Up' }).getAttribute('aria-disabled')).toBe('true')
    fireEvent.click(screen.getByRole('menuitem', { name: /Download it now/ })); await settle(20)
    expect(core.last('PUT', /^\/hub\/downloads\/d2$/).body).toEqual({ to: 'now' })
    expect([...document.querySelectorAll('.mdl-dl__name')].map((n) => n.textContent)).toEqual(['Later-3BQ8_0', 'Good-7BQ8_0'])
  })
  it('delete what came of one only after a yes', async () => {
    core.reply('GET', /^\/hub\/downloads$/, () => [download({ state: 'paused' })])
    core.reply('DELETE', /^\/hub\/downloads\/d1/, () => download({ state: 'paused' }))
    await show('/models/downloads')
    fireEvent.click(screen.getByLabelText('More for Good-7B')); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: /Remove…/ })); await settle(20)
    expect(core.all('DELETE', /downloads/)).toHaveLength(0)
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Remove' })); await settle(20)
    expect(core.last('DELETE', /downloads/).path).toContain('discard=true')
  })
})

describe('a model from another place', () => {
  const file = { address: 'https://files.example.org/m.gguf', host: 'files.example.org', name: 'm.gguf', size: 4 * GB, parts: 1, checksum: false, resumes: true, encrypted: true, own_network: false, title: 'Mist 7B', architecture: 'llama', size_label: '7B', context_length: 32768, quant: 'Q4_K_M', base_model: null, local_id: 'm', on_disk: false, needs_mb: 5000, fits: 'fits' }
  const seen = (more = {}) => ({ what: 'file', place: 'link', says: null, repo: null, quant: null, file, ...more })
  const typed = (text: string) => fireEvent.change(screen.getByRole('searchbox'), { target: { value: text } })

  it('is looked for on ModelScope when that is chosen, and stays so', async () => {
    core.reply('GET', /^\/hub\/models\?/, () => ({ place: 'modelscope', models: [found('qwen/Tiny-GGUF')], next: null, machine }))
    core.reply('GET', /^\/hub\/models\/qwen/, () => detail(found('qwen/Tiny-GGUF'), { place: 'modelscope', page: 'https://modelscope.cn/models/qwen/Tiny-GGUF' }))
    core.reply('POST', /^\/hub\/downloads$/, () => download())
    await show('/models/all'); await settle(20)
    fireEvent.click(screen.getByRole('radio', { name: 'ModelScope' })); await settle(40)
    expect(at).toBe('/models/all?at=modelscope')
    expect(core.last('GET', /^\/hub\/models\?/).path).toContain('place=modelscope')
    expect(core.last('GET', /^\/hub\/models\/qwen/).path).toContain('place=modelscope')
    fireEvent.click(document.querySelector('[data-item="Tiny"]')!); await settle(20)
    expect(at).toBe('/models/all/qwen/Tiny-GGUF?at=modelscope')
    fireEvent.click(screen.getByRole('button', { name: /^Download ·/ })); await settle(20)
    expect(core.last('POST', /^\/hub\/downloads$/).body).toMatchObject({ repo: 'qwen/Tiny-GGUF', place: 'modelscope' })
  })
  it('is known by its address in the search, looked at first, and downloaded after a yes', async () => {
    core.reply('POST', /^\/hub\/look$/, () => seen())
    core.reply('POST', /^\/hub\/downloads$/, () => download({ repo: '', place: 'link' }))
    await show()
    typed('https://files.example.org/m.gguf?key=1')
    expect(rows()).toEqual([])
    fireEvent.keyDown(screen.getByRole('searchbox'), { key: 'Enter' }); await settle(20)
    const dialog = within(screen.getByRole('dialog'))
    expect(core.last('POST', /look/).body).toEqual({ address: 'https://files.example.org/m.gguf?key=1', own_network: false })
    for (const said of ['Mist 7B', 'files.example.org', 'llama · 7B · Q4_K_M']) expect(dialog.getByText(said)).toBeTruthy()
    expect(dialog.getByText(/No checksum is given there/)).toBeTruthy()
    expect(core.all('POST', /downloads/)).toHaveLength(0)
    fireEvent.click(dialog.getByRole('button', { name: /^Download · 4.0 GB/ })); await settle(20)
    expect(core.last('POST', /downloads/).body).toEqual({ address: 'https://files.example.org/m.gguf?key=1', own_network: false })
    expect(screen.queryByRole('dialog')).toBeNull()
  })
  it('on this computer or its network is asked for only after a yes', async () => {
    core.reply('POST', /^\/hub\/look$/, (body) => ((body as { own_network: boolean }).own_network ? seen({ file: { ...file, own_network: true, encrypted: false } }) : { what: 'own_network', place: 'link', says: '192.168.1.5 is on your own network.', repo: null, quant: null, file: null }))
    core.reply('POST', /^\/hub\/downloads$/, () => download())
    await show()
    fireEvent.click(screen.getByLabelText('More for models')); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: /from an address/ })); await settle(20)
    const dialog = within(screen.getByRole('dialog'))
    fireEvent.change(dialog.getByLabelText('The model’s address'), { target: { value: 'http://192.168.1.5/m.gguf' } })
    fireEvent.click(dialog.getByRole('button', { name: 'Look' })); await settle(20)
    expect(dialog.getByText(/on your own network/)).toBeTruthy()
    fireEvent.click(dialog.getByRole('button', { name: 'Yes, look there' })); await settle(20)
    expect(core.last('POST', /look/).body).toMatchObject({ own_network: true })
    expect(dialog.getByText(/not encrypted/)).toBeTruthy()
    fireEvent.click(dialog.getByRole('button', { name: /^Download ·/ })); await settle(20)
    expect(core.last('POST', /downloads/).body).toMatchObject({ own_network: true })
  })
  it('opens as a page of its own where the address is one of Hugging Face or ModelScope', async () => {
    core.reply('POST', /^\/hub\/look$/, () => ({ what: 'model', place: 'modelscope', says: null, repo: 'qwen/Tiny-GGUF', quant: 'Q8_0', file: null }))
    core.reply('GET', /^\/hub\/models/, () => detail(found('qwen/Tiny-GGUF'), { place: 'modelscope' }))
    await show()
    typed('modelscope.cn/models/qwen/Tiny-GGUF')
    place('Look at what is there'); await settle(40)
    expect(at).toBe('/models/all/qwen/Tiny-GGUF?at=modelscope')
  })
  it('is told from words by its form', async () => {
    const { isAddress } = await import('@/data/hub')
    for (const a of ['https://x.org/a.gguf', 'hf.co/a/b', 'huggingface.co/a/b', 'files.example.org:8080/models/a.gguf']) expect(isAddress(a)).toBe(true)
    for (const w of ['qwen', 'unsloth/Qwen3-GGUF', 'what is https', 'a.gguf']) expect(isAddress(w)).toBe(false)
  })
})

describe('what is done with the models here', () => {
  const plan = { models: ['Slow-3B-Q4_K_M'], to: '/mnt/disk/models', new_folder: false, size: 4 * GB, room: 90 * GB, same_disk: false, unloads: ['Slow-3B-Q4_K_M'], leaves: [], problem: null }
  const moving = { models: ['Slow-3B-Q4_K_M'], to: '/mnt/disk/models', state: 'moving', now: 'Slow-3B-Q4_K_M', step: 'copying', total: 100, done: 40, moved: [], unloaded: [], problem: null, started_at: 1 }
  beforeEach(() => core.reply('GET', /^\/models\/folders$/, () => ({ own: '/home/me/models', folders: [{ path: '/mnt/disk/models', there: true, models: 2 }], download_to: null })))
  const menuOf = async (name: string, item: RegExp) => { fireEvent.click(screen.getByLabelText(`What to do with “${name}”`)); await settle(20); fireEvent.click(screen.getByRole(/Begin/.test(item.source) ? 'menuitemcheckbox' : 'menuitem', { name: item })); await settle(20) }

  it('say what a move means before it, and how far it is', async () => {
    core.reply('POST', /^\/models\/move\/plan$/, () => plan)
    core.reply('POST', /^\/models\/move$/, () => moving)
    core.reply('DELETE', /^\/models\/move$/, () => ({ ...moving, state: 'stopped', problem: 'The move was stopped. The model is where it was.' }))
    await show('/models/here/Slow-3B-Q4_K_M')
    await menuOf('Slow-3B', /Move to another folder/); await settle(40)
    const dialog = within(screen.getByRole('dialog'))
    expect(core.last('POST', /plan/).body).toEqual({ models: ['Slow-3B-Q4_K_M'], to: '/mnt/disk/models' })
    expect(dialog.getByText(/is loaded, and is unloaded first/)).toBeTruthy()
    // The others are listed when they are wanted too.
    expect(dialog.queryByRole('checkbox')).toBeNull()
    fireEvent.click(dialog.getByRole('button', { name: 'Move others with it…' })); await settle(20)
    expect(dialog.getAllByRole('checkbox').map((c) => (c as HTMLInputElement).checked || c.getAttribute('aria-checked') === 'true')).toEqual([true, false])
    fireEvent.click(dialog.getByRole('button', { name: 'Move 4.0 GB' })); await settle(20)
    expect(within(screen.getByRole('dialog')).getByRole('meter', { name: 'Moving' }).getAttribute('aria-valuenow')).toBe('40')
    expect(document.querySelector('[data-item="Slow-3B-Q4_K_M"]')!.textContent).toContain('Moving · 40%')
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Stop' })); await settle(20)
    expect(screen.getByRole('dialog').textContent).toContain('Not all of it was moved')
  })
  it('say how a move ended when nobody looks at it any more', async () => {
    core.reply('GET', /^\/models\/move$/, () => moving)
    await show('/models/here/Slow-3B-Q4_K_M'); await settle(20)
    const { useToasts } = await import('@/data/toasts')
    act(() => core.news.tells('model.move', 'Slow-3B-Q4_K_M', { ...moving, state: 'done', moved: ['Slow-3B-Q4_K_M'] })); await settle(20)
    expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['Slow-3B is in /mnt/disk/models now.'])
  })
  it('that are moved at once are said to be there once, in the dialog', async () => {
    const done = { ...moving, state: 'done', moved: ['Slow-3B-Q4_K_M'] }
    core.reply('POST', /^\/models\/move\/plan$/, () => plan)
    core.reply('POST', /^\/models\/move$/, () => { core.news.tells('model.move', 'Slow-3B-Q4_K_M', moving); core.news.tells('model.move', 'Slow-3B-Q4_K_M', done); return moving })
    await show('/models/here/Slow-3B-Q4_K_M')
    await menuOf('Slow-3B', /Move to another folder/); await settle(40)
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Move 4.0 GB' })); await settle(40)
    expect(screen.getByRole('dialog').textContent).toContain('is in /mnt/disk/models now')
    const { useToasts } = await import('@/data/toasts')
    expect(useToasts.getState().toasts).toEqual([])
  })
  it('are not moved where the core says why not', async () => {
    core.reply('POST', /^\/models\/move\/plan$/, () => ({ ...plan, problem: 'There is not enough room.' }))
    await show('/models/here/Slow-3B-Q4_K_M')
    await menuOf('Slow-3B', /Move to another folder/); await settle(40)
    expect(screen.getByText('There is not enough room.')).toBeTruthy()
    expect((within(screen.getByRole('dialog')).getByRole('button', { name: /^Move \d/ }) as HTMLButtonElement).disabled).toBe(true)
  })
  it('say when there is a newer version, which is taken or passed over', async () => {
    const newer = { models: [{ model: 'Slow-3B-Q4_K_M', place: 'huggingface', from: 'https://huggingface.co/maker/Slow', files: ['a.gguf'], size: 4 * GB, changed: '2026-12-20T00:00:00Z', looked_at: 1 }], looked_at: 1, of: 2 }
    core.reply('GET', /^\/models\/newer$/, () => newer)
    core.reply('DELETE', /^\/models\/.+\/newer$/, () => ({ ...newer, models: [] }))
    core.reply('POST', /^\/models\/.+\/newer$/, () => download({ replaces: 'Slow-3B-Q4_K_M' }))
    await show('/models/here/Slow-3B-Q4_K_M'); await settle(20)
    expect(document.querySelector('[data-item="Slow-3B-Q4_K_M"]')!.textContent).toContain('Newer')
    fireEvent.click(screen.getByRole('button', { name: 'Download it · 4.0 GB' })); await settle(20)
    expect(core.all('POST', /Slow.+newer$/)).toHaveLength(1)
    fireEvent.click(screen.getByRole('button', { name: 'Not this one' })); await settle(20)
    expect(screen.queryByText(/There is a newer version/)).toBeNull()
  })
  it('begin new sessions when that is chosen, and say so', async () => {
    core.reply('PUT', /^\/settings\/sessions\.model$/, (body) => ({ def: { id: 'sessions.model' }, value: (body as { value: string }).value }))
    await show('/models/here/Slow-3B-Q4_K_M')
    await menuOf('Slow-3B', /Begin new sessions with it/)
    expect(screen.getByText(/new sessions begin with it/)).toBeTruthy()
    expect(document.querySelector('[data-item="Slow-3B-Q4_K_M"]')!.textContent).toContain('begins new sessions')
  })
})

describe('the lists in the dialogs', () => {
  // A grid's column is as wide as its longest line unless told otherwise: one long path then took every "Take away" out of the dialog.
  it('are never wider than the dialog, however long a path is', () => {
    const css: string = readFileSync('src/features/models/models.css', 'utf8')
    for (const list of ['mdl-folders', 'mdl-pick']) expect(new RegExp(`\\n  \\.${list} \\{([^}]*)\\}`).exec(css)![1], list).toContain('grid-template-columns: minmax(0, 1fr);')
  })
})

describe('saved sets of settings', () => {
  const exact = { id: 's1', model: 'Slow-3B-Q4_K_M', name: 'Exact', thinking: {}, plain: { temperature: 0.1 }, created_at: 1, changed_at: 1 }
  it('are made, chosen and changed on the model’s page', async () => {
    let sets = { model: 'Slow-3B-Q4_K_M', chosen: null as string | null, sets: [] as (typeof exact)[] }
    core.reply('GET', /^\/models\/.+\/sets$/, (_, path) => ({ ...sets, model: decodeURIComponent(path.split('/')[2]!) }))
    core.reply('POST', /^\/models\/.+\/sets$/, () => { sets = { ...sets, sets: [exact] }; return exact })
    core.reply('PUT', /^\/models\/.+\/set$/, (body) => (sets = { ...sets, chosen: (body as { set: string | null }).set }))
    const none = { sent: {}, in_effect: { temperature: 0.8 }, from: 'runtime' }
    const view = { model: 'Slow-3B-Q4_K_M', thinking: none, plain: { ...none, in_effect: { temperature: 0.1 }, from: 'yours' }, maker: null, in_file: {}, runtime: { temperature: 0.8 }, yours: { thinking: {}, plain: { temperature: 0.1 } } }
    core.reply('GET', /^\/models\/.+\/settings\?set=s1$/, () => view)
    core.reply('PUT', /^\/models\/.+\/settings\?set=s1$/, () => view)
    await show('/models/here/Slow-3B-Q4_K_M'); await settle(20)
    fireEvent.click(screen.getByRole('button', { name: 'Save a set…' })); await settle(20)
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'Exact' } })
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Save' })); await settle(40)
    expect(core.last('POST', /sets$/).body).toEqual({ name: 'Exact', like: null })
    expect(core.last('PUT', /set$/).body).toEqual({ set: 's1' })
    expect(screen.getByText('temperature 0.1')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Change…' })); await settle(20)
    const dialog = within(screen.getByRole('dialog'))
    expect(dialog.getByText('“Exact”')).toBeTruthy()
    fireEvent.click(dialog.getByRole('button', { name: 'Keep these' })); await settle(20)
    expect(core.last('PUT', /settings/).path).toContain('?set=s1')
  })
  it('are chosen for one session, and a model without any shows nothing there', async () => {
    const { SessionSetField } = await import('@/features/models/sets')
    let now = { model: 'Slow-3B-Q4_K_M', chosen: null as string | null, in_use: null as string | null, of_model: null, sets: [exact] }
    core.reply('GET', /^\/sessions\/a\/model-set$/, () => now)
    core.reply('GET', /^\/sessions\/b\/model-set$/, () => ({ ...now, sets: [] }))
    core.reply('PUT', /^\/sessions\/a\/model-set$/, () => (now = { ...now, chosen: 's1', in_use: 's1' }))
    render(<><SessionSetField session="a" model="Slow-3B-Q4_K_M" /><SessionSetField session="b" model="Slow-3B-Q4_K_M" /></>); await settle(20)
    expect(screen.getAllByRole('button')).toHaveLength(1)
    fireEvent.click(screen.getByRole('button', { name: 'Settings: As usual' })); await settle(20)
    fireEvent.click(screen.getByRole('menuitemcheckbox', { name: 'Exact' })); await settle(20)
    expect(core.last('PUT', /model-set$/).body).toEqual({ set: 's1' })
    expect(screen.getByRole('button', { name: 'Settings: Exact' })).toBeTruthy()
  })
})

describe('the models for other programs', () => {
  const key = { id: 'k1', name: 'My editor', start: 'dmk_ab12', created_at: 1, last_used_at: null, asked: 0 }
  const state = (more = {}) => ({ on: true, beyond: false, loads: true, origins: '', address: 'http://127.0.0.1:7341/v1', remote_address: null, keys: [] as (typeof key)[], going: 0, ...more })
  const line = (more = {}) => ({ id: 3, at: Date.now(), key_id: 'k1', key_name: 'My editor', program: 'OpenAI/Python', source: '', model: 'Slow-3B-Q4_K_M', what: 'chat', state: 'done', why: null, read: 1200, written: 80, took_ms: 2400, ...more })
  it('say where to ask, and show a new key once', async () => {
    let now = state()
    core.reply('GET', /^\/given$/, () => now)
    core.reply('GET', /^\/given\/log/, () => ({ lines: [], more: false }))
    core.reply('POST', /^\/given\/keys$/, () => { now = state({ keys: [key] }); return { key, secret: 'dmk_ab12-the-whole-of-it' } })
    core.reply('DELETE', /^\/given\/keys\/k1$/, () => { now = state(); return key })
    await show('/models/programs'); await settle(20)
    expect(screen.getByText('On, for this computer only')).toBeTruthy()
    expect(screen.getAllByText(/127\.0\.0\.1:7341\/v1/).length).toBeGreaterThan(0)
    fireEvent.click(screen.getByRole('button', { name: 'New key…' })); await settle(20)
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'My editor' } })
    fireEvent.click(screen.getByRole('button', { name: 'Make the key' })); await settle(20)
    expect((screen.getByLabelText('The key') as HTMLInputElement).value).toBe('dmk_ab12-the-whole-of-it')
    fireEvent.click(screen.getByRole('button', { name: 'Done' })); await settle(20)
    expect(document.body.textContent).not.toContain('the-whole-of-it')
    fireEvent.click(screen.getByLabelText('More for My editor')); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: /Take it back/ })); await settle(20)
    expect(core.all('DELETE', /given/)).toHaveLength(0)
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Take it back' })); await settle(20)
    expect(screen.getByText('No keys yet')).toBeTruthy()
  })
  it('say who asked for what, are searched, and are deleted after a yes', async () => {
    let log = { lines: [line(), line({ id: 2, state: 'refused', why: 'its key is not known', key_id: null, key_name: '', program: 'curl', source: '192.168.1.7', read: null, written: null })], more: true }
    core.reply('GET', /^\/given$/, () => state({ keys: [key] }))
    core.reply('GET', /^\/given\/log/, () => log)
    core.reply('DELETE', /^\/given\/log$/, () => { log = { lines: [], more: false }; return {} })
    await show('/models/programs'); await settle(20)
    const lines = [...document.querySelectorAll('.mdl-line')].map((l) => l.textContent)
    expect(lines[0]).toContain('OpenAI/Python · My editor')
    expect(lines[0]).toContain('1.2k read, 80 written · 2.4 s')
    expect(lines[1]).toContain('Refused: its key is not known · from 192.168.1.7')
    fireEvent.click(screen.getByRole('button', { name: 'Show more' })); await settle(20)
    expect(core.last('GET', /given\/log/).path).toContain('before=2')
    fireEvent.change(screen.getByLabelText('Search what they asked'), { target: { value: 'curl' } }); await settle(280)
    expect(core.last('GET', /given\/log/).path).toContain('q=curl')
    fireEvent.click(screen.getByRole('button', { name: 'Delete the log…' })); await settle(20)
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' })); await settle(20)
    expect(core.all('DELETE', /given\/log/)).toHaveLength(1)
  })
})
