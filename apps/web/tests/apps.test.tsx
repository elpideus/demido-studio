/* The apps a person has: opened in windows of their own, looked after in the library. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { FakeCore, Refusal, settle } from './fake-core'

let core: FakeCore
beforeEach(() => { core = new FakeCore(); localStorage.clear(); vi.resetModules() })

const APP = (id: string, more: object = {}) => ({ id, name: id[0].toUpperCase() + id.slice(1), description: `What ${id} is for.`, icon: 'leaf', version: 1, versions: 1, needs: ['storage', 'network:api.example.org'], granted: ['storage'], in_dock: true, from: 'added from a file', added_at: 1, changed_at: 1, width: null, height: null, ...more })
let apps: ReturnType<typeof APP>[]

async function show(path = '/apps') {
  apps = [APP('tally'), APP('leaf', { version: 2, versions: 3 })]
  core.reply('GET', /^\/apps$/, () => apps)
  core.reply('GET', /^\/apps\/\w+\/data$/, () => ['days', 'a/b'])
  core.reply('GET', /^\/apps\/\w+\/versions$/, () => [3, 2, 1].map((n) => ({ n, name: 'Leaf', size: 900, needs: [] })))
  // Each piece from the same copy as the screen's: what the desktop has open is asked of it.
  const [{ feature }, { useDesk }, { TooltipProvider }] = await Promise.all([import('@/features/apps'), import('@/desktop/store'), import('@/ui')])
  render(<TooltipProvider><MemoryRouter initialEntries={[path]}><Routes><Route path="/apps/*" element={<feature.Page />} /></Routes></MemoryRouter></TooltipProvider>)
  await settle(20)
  return { opened: () => useDesk.getState().wins.map((w) => w.path) }
}
const press = async (el: HTMLElement) => { act(() => { fireEvent.click(el) }); await settle(20) }
const choose = (name: string) => press([...document.querySelectorAll<HTMLElement>('.scr__side .d-row')].find((r) => r.dataset.item === name)!)
const page = () => within(document.querySelector<HTMLElement>('.scr__main')!)
const file = async (name: string, text: string) => { fireEvent.change(document.querySelector('input[type=file]')!, { target: { files: [new File([text], name)] } }); await settle(20) }

describe('the library of apps', () => {
  it('opens an app in a window of its own, and stays', async () => {
    const { opened } = await show()
    await press(screen.getByRole('button', { name: 'Open Tally' }))
    expect(opened()).toEqual(['/apps/tally'])
    expect(screen.getByRole('button', { name: 'Open Leaf' })).toBeTruthy()
  })

  it('gives and takes back what an app may use, one thing at a time', async () => {
    core.reply('PATCH', /^\/apps\/tally$/, (b) => { apps = apps.map((a) => (a.id === 'tally' ? { ...a, ...(b as object) } : a)); return apps[0] })
    await show(); await choose('Tally')
    await press(page().getByRole('switch', { name: 'Reach api.example.org' }))
    expect(core.last('PATCH', /tally$/).body).toEqual({ granted: ['storage', 'network:api.example.org'] })
    await press(page().getByRole('switch', { name: 'Keep data of its own' }))
    expect(core.last('PATCH', /tally$/).body).toEqual({ granted: ['network:api.example.org'] })
    await press(page().getByRole('switch', { name: 'On the dock' }))
    expect(core.last('PATCH', /tally$/).body).toEqual({ in_dock: false })
  })

  it('says that the apps could not be read, never that there are none', async () => {
    await show('/apps'); vi.resetModules(); document.body.innerHTML = ''
    core.reply('GET', /^\/apps$/, () => new Refusal(500, 'internal', 'No.'))
    const [{ feature }, { TooltipProvider }] = await Promise.all([import('@/features/apps'), import('@/ui')])
    render(<TooltipProvider><MemoryRouter initialEntries={['/apps']}><Routes><Route path="/apps/*" element={<feature.Page />} /></Routes></MemoryRouter></TooltipProvider>); await settle(20)
    expect(screen.getAllByText(/could not be read/)).toHaveLength(1)
    expect(screen.queryByText('No apps yet')).toBeNull()
    core.reply('GET', /^\/apps$/, () => [APP('tally')])
    await press(screen.getByRole('button', { name: 'Try again' }))
    expect(screen.getByRole('button', { name: 'Open Tally' })).toBeTruthy()
  })

  it('asks before an app, or what it keeps, is deleted', async () => {
    core.reply('DELETE', /^\/apps\//, () => null)
    await show(); await choose('Leaf')
    await press(screen.getByRole('button', { name: 'Delete it…' }))
    expect(core.all('DELETE', /./)).toHaveLength(0)
    await press(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' }))
    expect(core.all('DELETE', /./).map((a) => a.path)).toEqual(['/apps/leaf/data/days', '/apps/leaf/data/a%2Fb'])
  })

  it('goes back to an earlier version', async () => {
    core.reply('POST', /^\/apps\/leaf\//, () => apps[1])
    await show(); await choose('Leaf')
    expect(page().getAllByText('In use')).toHaveLength(1)
    await press(page().getAllByRole('button', { name: 'Use this one' })[1])
    expect(core.last('POST', /leaf/).path).toBe('/apps/leaf/versions/1')
  })

  it('says in plain words that a file is not an app', async () => {
    await show()
    const { useToasts } = await import('@/data/toasts')
    await file('holiday.json', 'nonsense')
    expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['“holiday.json” is not an app file.'])
    expect(core.all('POST', /check/)).toHaveLength(0)
  })

  it('asks a model to change an app in a session of its own, with the person’s words first', async () => {
    core.reply('GET', /^\/sessions$/, () => [])
    core.reply('GET', /^\/sessions\/s1$/, () => ({ session: { id: 's1', title: '' }, messages: [] }))
    core.reply('POST', /^\/sessions$/, () => ({ id: 's1', title: '' }))
    core.reply('PATCH', /^\/sessions\/s1$/, () => ({ id: 's1' }))
    core.reply('POST', /^\/sessions\/s1\/messages$/, () => ({ said: { id: 'm1' }, answer: { id: 'm2' } }))
    const { opened } = await show()
    await choose('Leaf')
    await press(page().getByRole('button', { name: 'Change…' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'What should be different' }), { target: { value: 'Bigger leaves' } })
    const ask = () => screen.getByRole<HTMLButtonElement>('button', { name: 'Ask a model' })
    // Without a model there is nobody to ask, and it says so.
    await settle(5)
    expect(ask().disabled).toBe(true)
    expect(screen.getByText(/No model to ask/)).toBeTruthy()
    const { useLocal } = await import('@/data/local-models')
    act(() => { useLocal.setState({ list: { models: [{ id: 'small' }] } } as never) })
    await press(ask())
    expect(core.last('PATCH', /s1$/).body).toMatchObject({ title: 'Change Leaf: Bigger leaves' })
    // What Demido adds comes after the words, in the form the core knows as not the person's own.
    expect((core.last('POST', /messages$/).body as { content: string }).content).toMatch(/^Bigger leaves\n\n\(This is about my app “Leaf” in Demido: read it, then change it\.\)$/)
    expect(opened()).toContain('/sessions/s1')
  })
})

describe('an app that has the keyboard', () => {
  it('leaves Demido its own keys, and can press none itself', async () => {
    const { AppFrame } = await import('@/features/apps/frame')
    render(<MemoryRouter><AppFrame app={APP('tally') as never} /></MemoryRouter>)
    const frame = document.querySelector('iframe')!
    const heard: string[] = [], hears = (e: KeyboardEvent) => { heard.push(e.key) }
    const says = (key: object) => act(async () => { window.dispatchEvent(new MessageEvent('message', { data: { demido: 1, key }, source: frame.contentWindow })) })
    window.addEventListener('keydown', hears)
    try {
      await says({ key: 'k', ctrlKey: true })
      expect(heard, 'the keyboard is not in it').toEqual([])
      frame.focus()
      await says({ key: 'k', ctrlKey: true }); await says({ key: 'Enter' }); await says({ key: 'q', ctrlKey: true })
      expect(heard).toEqual(['k'])
      Object.defineProperty(navigator, 'userActivation', { value: { isActive: false }, configurable: true })
      await says({ key: 'j', ctrlKey: true })
      expect(heard, 'nobody pressed anything').toEqual(['k'])
    } finally { window.removeEventListener('keydown', hears); Reflect.deleteProperty(navigator, 'userActivation') }
  })
})
