/* The first start: one choice that suits this computer, getting it, leaving it for later, and what it says when it cannot. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter, useLocation } from 'react-router'
import type { SetupPlan } from '@/features/sessions/start'
import { FakeCore, Refusal, settle } from './fake-core'

const GB = 1024 ** 3
const plan = (more: Partial<SetupPlan> = {}): SetupPlan => ({
  runtime: { installed: false, installing: null, offer: { id: 'vulkan', name: 'llama.cpp (Vulkan)', why: '', size: 0.1 * GB }, problem: null, broken: null, caution: null, failed: null },
  models: 0, first_model: { repo: 'someone/Little-4B-GGUF', quant: 'Q4_K_M', local_id: 'Little-4B-Q4_K_M', size: 2.4 * GB, why: 'The largest that fits this graphics card whole.' },
  first_model_problem: null, downloading: null, ready: false, ...more,
})
const there = { ...plan().runtime, installed: true, offer: null }
const cannot = { ...plan().runtime, broken: { id: 'a', name: 'llama.cpp (CUDA)', problem: 'A library is missing.' } }
const coming = { id: 'd1', repo: 'someone/Little-4B-GGUF', quant: 'Q4_K_M', local_id: 'Little-4B-Q4_K_M', files: [], total: 2.4 * GB, done: 0.6 * GB, state: 'downloading' as const, problem: null, started_at: 1 }

let core: FakeCore, now: SetupPlan, where = ''
const Where = () => { where = useLocation().pathname; return null }
beforeEach(() => {
  vi.resetModules()
  core = new FakeCore()
  core.reply('GET', /^\/setup$/, () => now)
  core.reply('GET', /^\/system$/, () => ({ os: { name: 'Linux', version: '1', kernel: '1', arch: 'x86_64' }, cpu: { model: 'A processor', threads: 8, features: [] }, memory: { total_gb: 31.2, available_gb: 20 }, gpus: [{ name: 'A graphics card', vram_gb: 12, shares_memory: false }] }))
})
async function show(p: SetupPlan, inSetup = false) {
  now = p
  const { GettingStarted, useSetupPlan } = await import('@/features/sessions/start')
  const First = () => { const { plan, again } = useSetupPlan(); return plan && <GettingStarted plan={plan} again={again} inSetup={inSetup} /> }
  render(<MemoryRouter><Where /><First /></MemoryRouter>)
  await settle(30)
}
const press = async (name: string) => { await act(async () => { fireEvent.click(screen.getByRole('button', { name })) }); await settle(30) }

describe('the first start', () => {
  it('says what Demido is, and offers one choice with why, its size and its time', async () => {
    await show(plan())
    expect(screen.getByRole('heading', { name: 'Welcome to Demido' })).toBeTruthy()
    const best = screen.getByRole('region', { name: 'On this computer' })
    expect(best.textContent).toContain('Little-4B')
    expect(best.textContent).toContain('The largest that fits this graphics card whole.')
    expect(best.textContent).toContain('A graphics card with 12 GB, and 31 GB of memory')
    expect(best.textContent).toMatch(/2\.5 GB to download: about 8 min at 50 Mbit\/s/)
    expect(document.querySelectorAll('.d-button--primary')).toHaveLength(1)
  })
  it('gets it with one press, and shows what comes while the rest can be used', async () => {
    core.reply('POST', /^\/setup$/, () => { now = plan({ runtime: there, downloading: coming }); return now })
    await show(plan())
    await press('Get it')
    expect(core.last('POST', /^\/setup$/).body).toEqual({})
    expect(screen.getByText(/614 MB of 2\.4 GB/)).toBeTruthy()
    expect(screen.getByText(/goes on if you close the window/)).toBeTruthy()
    core.reply('DELETE', /^\/hub\/downloads\/d1$/, () => coming)
    core.reply('GET', /^\/hub\/downloads$/, () => [{ ...coming, state: 'stopped' }])
    now = plan({ runtime: there })
    await press('Stop')
    await settle(1100)
    expect(core.all('DELETE', /downloads\/d1/)).toHaveLength(1)
    expect(screen.getByText(/Stopped at 614 MB of 2\.4 GB/)).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Go on' })).toBeTruthy()
  })
  it('can be left for later, and taken up again', async () => {
    await show(plan())
    await press('Later')
    expect(screen.getByRole('heading', { name: 'Nothing can answer yet' })).toBeTruthy()
    await press('Get a model')
    expect(screen.getByRole('heading', { name: 'Welcome to Demido' })).toBeTruthy()
  })
  it('leads to a model elsewhere, and to a server of the person’s own', async () => {
    await show(plan())
    await press('Connect one')
    expect(where).toBe('/providers')
    await press('Add it')
    expect(where).toBe('/providers/own')
  })
  it('says why there is no choice, with a way to ask again instead of a button that cannot work', async () => {
    await show(plan({ runtime: there, first_model: null, first_model_problem: 'Hugging Face did not answer.' }))
    expect(screen.getByText('Hugging Face did not answer.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Get it' })).toBeNull()
    now = plan({ runtime: there })
    await press('Try again')
    expect(screen.getByRole('button', { name: 'Get it' })).toBeTruthy()
  })
  it('says why it did not begin', async () => {
    core.reply('POST', /^\/setup$/, () => new Refusal(422, 'invalid', 'The disk is full.'))
    await show(plan())
    await press('Get it')
    expect(screen.getByText('The disk is full.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy()
  })
  it('does not take a runtime that does not start for a ready one, and offers the next', async () => {
    core.reply('POST', /^\/setup$/, () => now)
    await show(plan({ runtime: cannot, models: 1, first_model: null }))
    expect(screen.getByRole('heading', { name: 'Demido cannot run models yet' })).toBeTruthy()
    expect(screen.getByText('A library is missing.')).toBeTruthy()
    expect(screen.getByRole('region', { name: 'On this computer' }).textContent).toContain('The next one to try is llama.cpp (Vulkan).')
    await press('Get it')
    expect(core.all('POST', /^\/setup$/)).toHaveLength(1)
  })
  it('says where every runtime was tried, with the way to what can be done', async () => {
    await show(plan({ runtime: { ...cannot, offer: null, problem: 'Every build was tried.' }, models: 1, first_model: null }))
    expect(screen.getByText('Every build was tried.')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Get it' })).toBeNull()
    await press('See what can be done')
    expect(where).toBe('/setup/runtime')
  })
  it('still says why an installation failed when the window is loaded again', async () => {
    await show(plan({ runtime: { ...plan().runtime, failed: { backend: 'vulkan', problem: 'The disk is full.', at: 1 } } }))
    expect(screen.getByText('The disk is full.')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy()
  })
  it('says that a runtime sees no graphics card, and gets another one on its own', async () => {
    core.reply('POST', /^\/setup$/, () => now)
    await show(plan({ runtime: { ...plan().runtime, installed: true, caution: 'It sees no graphics card.' } }))
    expect(screen.getByText('It sees no graphics card.')).toBeTruthy()
    await press('Try llama.cpp (Vulkan)')
    expect(core.last('POST', /^\/setup$/).body).toEqual({ runtime: true, model: false })
  })
  it('is without its welcome and without “Later” in Setup', async () => {
    await show(plan(), true)
    expect(screen.queryByRole('heading', { name: 'Welcome to Demido' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Later' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Get it' })).toBeTruthy()
  })
})
