/* Setup: this computer and the parts Demido runs on it. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { FakeCore, settle } from './fake-core'

let core: FakeCore
beforeEach(() => {
  core = new FakeCore(); localStorage.clear(); vi.resetModules()
  core.reply('GET', /^\/runtime$/, () => ({ runtime: 'llama.cpp', folder: '/x', installed: [], installing: null }))
})
const plan = (installed: boolean, models: number, more = {}) => ({ runtime: { installed, installing: null, offer: { id: 'cuda', name: 'CUDA', why: '', size: 9e7 }, problem: null, broken: null, caution: null, failed: null, ...more }, models, first_model: null, first_model_problem: null, downloading: null, ready: false })
async function show(path = '/setup') {
  const { feature } = await import('@/features/setup')
  render(<MemoryRouter initialEntries={[path]}><Routes><Route path="/setup/*" element={<feature.Page />} /></Routes></MemoryRouter>)
  await settle(20)
}
const title = () => screen.getByRole('heading', { level: 1 }).textContent

describe('the Setup screen', () => {
  it('opens at the first part that is missing', async () => {
    core.reply('GET', /^\/setup$/, () => plan(false, 0))
    await show()
    expect(title()).toBe('Model runtime')
    expect(screen.getByText('None yet')).toBeTruthy()
  })
  it('does not call a runtime ready that does not start', async () => {
    core.reply('GET', /^\/setup$/, () => plan(false, 3, { broken: { id: 'b1-vulkan', name: 'llama.cpp b1 (Vulkan)', problem: 'A library is missing.' } }))
    core.reply('POST', /^\/setup$/, () => plan(false, 3))
    core.reply('GET', /^\/runtime$/, () => ({ runtime: 'llama.cpp', folder: '/x', installed: [{ id: 'b1-vulkan', runtime: 'llama.cpp', name: 'llama.cpp b1 (Vulkan)', build: 'b1', backend: 'vulkan', files: [], checked: true, server: null, version: null, devices: [], installed_at: 1, size: 1e8, problem: 'A library is missing.', caution: null }], installing: null }))
    await show('/setup/runtime')
    expect(screen.getByRole('button', { name: /^Model runtime.*Does not start/ })).toBeTruthy()
    expect(screen.getAllByText('A library is missing.')).toHaveLength(1)
    // The next one, with one button, and the model with it left alone.
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Try CUDA' })) })
    await settle(20)
    expect(core.last('POST', /^\/setup$/).body).toEqual({ runtime: true, model: false })
  })
  it('says why the last installation failed, until another one begins', async () => {
    core.reply('GET', /^\/setup$/, () => plan(false, 0, { failed: { backend: 'cuda', problem: 'The disk is full.', at: 1 } }))
    await show('/setup/runtime')
    expect(screen.getByText('The last installation failed. The disk is full.')).toBeTruthy()
  })
  it('opens at a model when only that is missing', async () => {
    core.reply('GET', /^\/setup$/, () => plan(true, 0))
    await show()
    expect(title()).toBe('A model')
  })
  it('opens at this computer when nothing is, and goes where asked', async () => {
    core.reply('GET', /^\/setup$/, () => plan(true, 3))
    await show()
    expect(title()).toBe('This computer')
    fireEvent.click(document.querySelector('[data-item="A model"]')!)
    expect(title()).toBe('A model')
    expect(screen.getByText('3 models in the models folder')).toBeTruthy()
  })
})
