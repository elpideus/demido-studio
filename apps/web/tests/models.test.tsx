/* Models: those on this computer, those on Hugging Face, what is coming, and what is said of each. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen, within } from '@testing-library/react'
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
  model: m, revision: 'abcdef0123456789', vision_part: null, others: [], card: 'A **card**.', page: `https://huggingface.co/${m.id}`, machine,
  quants: [
    { name: 'Q8_0', files: [{ path: 'a-Q8_0.gguf', size: 7 * GB, sha256: null }], size: 7 * GB, needs_mb: 9700, fits: 'fits', recommended: true, on_disk: false, local_id: 'a-Q8_0' },
    { name: 'F16', files: [{ path: 'a-F16.gguf', size: 14 * GB, sha256: null }], size: 14 * GB, needs_mb: 40000, fits: 'no', recommended: false, on_disk: false, local_id: 'a-F16' },
  ], ...more,
})
const download = (more: Partial<Download> = {}): Download => ({ id: 'd1', repo: 'maker/Good-7B-GGUF', quant: 'Q8_0', local_id: 'Good-7B-Q8_0', files: ['a'], total: 10 * GB, done: 4 * GB, state: 'downloading', problem: null, started_at: 1, ...more })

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
    const { nameOf } = await import('@/features/models/words')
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
  it('say how fast a download comes only once that is known', async () => {
    const { rateOf, leftOf } = await import('@/features/models/words')
    expect(rateOf([])).toBeNull()
    expect(rateOf([[0, 5]])).toBeNull()
    expect(rateOf([[0, 0], [500, 900]])).toBeNull()
    expect(rateOf([[0, 100], [4000, 100]])).toBeNull()
    expect(rateOf([[0, 0], [2000, 4000]])).toBe(2000)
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
  it('are deleted only after a yes, and never from a folder of the person', async () => {
    list = listOf([model('Mine-3B-Q4_K_M', { folder: '/mnt/disk/models' }), model('Own-3B-Q4_K_M')])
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
  it('show how far each is, wherever one is in Models, and stop when asked', async () => {
    core.reply('GET', /^\/hub\/downloads$/, () => [download(), download({ id: 'd2', local_id: 'Later-3B-Q4_K_M', state: 'waiting', done: 0, started_at: 2 })])
    core.reply('DELETE', /^\/hub\/downloads\/d1$/, () => download({ state: 'stopped' }))
    await show()
    expect(rows().slice(0, 2)).toEqual(['Good-7B', 'Later-3B'])
    expect(document.querySelector('[data-item="Downloads"] .d-count')!.textContent).toBe('2')
    place('Downloads'); await settle(20)
    expect(screen.getByRole('meter', { name: 'How far Good-7B is' }).getAttribute('aria-valuenow')).toBe('40')
    fireEvent.click(screen.getAllByRole('button', { name: 'Stop' })[0]!); await settle(20)
    expect(core.all('DELETE', /^\/hub\/downloads\/d1$/)).toHaveLength(1)
  })
  it('delete what came of one only after a yes', async () => {
    core.reply('GET', /^\/hub\/downloads$/, () => [download({ state: 'stopped' })])
    core.reply('DELETE', /^\/hub\/downloads\/d1/, () => download({ state: 'stopped' }))
    await show('/models/downloads')
    fireEvent.click(screen.getByLabelText('More for Good-7B')); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: /Remove what was downloaded/ })); await settle(20)
    expect(core.all('DELETE', /downloads/)).toHaveLength(0)
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Remove' })); await settle(20)
    expect(core.last('DELETE', /downloads/).path).toContain('discard=true')
  })
})
