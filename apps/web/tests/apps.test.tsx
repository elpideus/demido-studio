/* The apps a person has: opened in windows of their own, looked after in the library. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { FakeCore, Refusal, settle } from './fake-core'
import source from '../../../core/crates/demido-core/src/apps.rs?raw'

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

  it('says in plain words what a file is, when it is no app', async () => {
    core.reply('POST', /^\/apps\/check$/, () => new Refusal(422, 'invalid', 'The app has no page: there is nothing in it to show.'))
    await show()
    const said = async (name: string, text: string) => { await file(name, text); const d = screen.getByRole('dialog'), t = d.textContent!; await press(within(d).getByRole('button', { name: 'Close' })); return t }
    expect(await said('holiday.json', 'nonsense')).toContain('“holiday.json” could not be added')
    expect(await said('page.html', '<!doctype html><p>Hi</p>')).toContain('It is a web page, not an app’s file.')
    expect(await said('half.json', '{ "name": "Half"')).toContain('It is damaged, or only a part of it is there.')
    expect(await said('zip.json', 'PK\u0003\u0004\u0000\u0000')).toContain('It is not text')
    expect(await said('empty.json', '')).toContain('It is empty.')
    expect(core.all('POST', /check/)).toHaveLength(0)
    expect(await said('other.json', '{"name": "Other"}')).toContain('The app has no page: there is nothing in it to show.')
  })

  it('gives an app another name, and its own back', async () => {
    core.reply('PATCH', /^\/apps\/tally$/, (b) => { const { name } = b as { name: string }; apps = apps.map((a) => (a.id === 'tally' ? { ...a, name: name || 'Tally', own_name: name ? 'Tally' : null } : a)); return apps[0] })
    await show(); await choose('Tally')
    const rename = async (name: string) => { await press(page().getByRole('button', { name: `What to do with “${name}”` })); await press(await screen.findByRole('menuitem', { name: 'Rename…' })) }
    await rename('Tally')
    fireEvent.change(screen.getByLabelText(/Your name for it/), { target: { value: '  Counting ' } })
    await press(screen.getByRole('button', { name: 'Rename' }))
    expect(core.last('PATCH', /tally$/).body).toEqual({ name: 'Counting' })
    expect(page().getByRole('heading', { name: 'Counting' })).toBeTruthy()
    await rename('Counting')
    await press(screen.getByRole('button', { name: 'Back to “Tally”' }))
    expect(core.last('PATCH', /tally$/).body).toEqual({ name: '' })
    expect(page().getByRole('heading', { name: 'Tally' })).toBeTruthy()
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
    expect((core.last('POST', /messages$/).body as { content: string }).content).toMatch(/^Bigger leaves\n\n\(This is about my app “Leaf” in Demido\. Read it with read_app first, then change it with change_app\.\)$/)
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

describe('an app that asks without end', () => {
  it('leaves the window its own requests, and loses none of its own', async () => {
    const { AppFrame } = await import('@/features/apps/frame')
    const { unmount } = render(<MemoryRouter><AppFrame app={APP('tally') as never} /></MemoryRouter>)
    const frame = document.querySelector('iframe')!
    const says = (id: number, key: string) => window.dispatchEvent(new MessageEvent('message', { data: { demido: 1, id, method: 'storage.set', params: { key, value: id } }, source: frame.contentWindow }))
    const told: { id: number; error?: string }[] = []
    vi.spyOn(frame.contentWindow!, 'postMessage').mockImplementation(((m: { id: number; error?: string }) => { told.push(m) }) as never)
    for (let i = 0; i < 1100; i++) says(i, `k${i}`)
    await settle()
    const saved = () => core.all('PUT', /^\/apps\/tally\/data\//)
    expect(saved().length).toBeLessThan(20)
    expect(told.filter((m) => m.error).length, 'what there is no room for is said, not dropped').toBe(94)
    // Closed before all of it was kept: the rest is still kept, in its order.
    unmount()
    for (let i = 0; i < 1006; i++) await act(async () => { await saved()[i].answer(null); })
    expect(saved().map((a) => (a.body as { value: number }).value)).toEqual([...Array(1006).keys()])
  })
})

describe('an app that writes one thing again and again', () => {
  it('leaves the newest, also when it is closed at once, and answers all of them', async () => {
    const { AppFrame } = await import('@/features/apps/frame')
    const { unmount } = render(<MemoryRouter><AppFrame app={APP('tally') as never} /></MemoryRouter>)
    const frame = document.querySelector('iframe')!
    const answered: number[] = []
    vi.spyOn(frame.contentWindow!, 'postMessage').mockImplementation(((m: { id: number; error?: string }) => { if (!m.error) answered.push(m.id) }) as never)
    const says = (id: number, method: string, value?: string) => window.dispatchEvent(new MessageEvent('message', { data: { demido: 1, id, method, params: { key: 'at', value } }, source: frame.contentWindow }))
    for (let i = 1; i <= 500; i++) says(i, 'storage.set', `${i}`)
    await settle()
    const saved = () => core.all('PUT', /^\/apps\/tally\/data\/at$/)
    expect(saved().map((a) => a.body)).toEqual([{ value: '1' }])
    await act(async () => { await saved()[0]!.answer(true) }); await settle()
    expect(saved().map((a) => a.body)).toEqual([{ value: '1' }, { value: '500' }])
    await act(async () => { await saved()[1]!.answer(true) }); await settle()
    expect(answered, 'each write is answered').toHaveLength(500)
    // Written, then taken away while that is under way, and the window closed at once.
    says(501, 'storage.set', 'x'); says(502, 'storage.remove')
    unmount()
    await act(async () => { await saved()[2]!.answer(true) }); await settle()
    expect(core.all('DELETE', /^\/apps\/tally\/data\/at$/)).toHaveLength(1)
  })
})

describe('an app that may start sessions', () => {
  it('starts one for each press of the person’s, and none by itself', async () => {
    core.reply('POST', /^\/sessions$/, () => ({ id: 's1', title: '' })); core.reply('GET', /^\/sessions$/, () => [])
    const { AppFrame } = await import('@/features/apps/frame')
    render(<MemoryRouter><AppFrame app={APP('tally', { granted: ['sessions'] }) as never} /></MemoryRouter>)
    const frame = document.querySelector('iframe')!
    const starts = async () => { act(() => { window.dispatchEvent(new MessageEvent('message', { data: { demido: 1, id: 1, method: 'sessions.start', params: { text: 'Buy this' } }, source: frame.contentWindow })) }); await settle(5) }
    const press = (isActive: boolean) => Object.defineProperty(navigator, 'userActivation', { value: { isActive }, configurable: true })
    try {
      press(false); await starts(); await starts()
      expect(core.all('POST', /^\/sessions$/)).toHaveLength(0)
      press(true); await starts(); press(false); await starts(); await starts()
      expect(core.all('POST', /^\/sessions$/)).toHaveLength(1)
    } finally { Reflect.deleteProperty(navigator, 'userActivation') }
  })
})

describe('an app with a fault in it', () => {
  it('says so in its window, and a model can be asked to mend it, with what it said', async () => {
    const { AppFrame } = await import('@/features/apps/frame')
    const { rerender } = render(<MemoryRouter><AppFrame app={APP('tally') as never} /></MemoryRouter>)
    const frame = document.querySelector('iframe')!
    const says = (source: unknown) => act(async () => { window.dispatchEvent(new MessageEvent('message', { data: { demido: 1, fault: 'count is not defined' }, source: source as Window })) })
    await says(window)
    expect(screen.queryByText(/does not work/), 'another page said it').toBeNull()
    await says(frame.contentWindow)
    expect(screen.getByText(/does not work/).textContent).toContain('“count is not defined”')
    await press(screen.getByRole('button', { name: 'Mend it…' }))
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'What should be different' }).value).toContain('“count is not defined”')
    await press(screen.getByRole('button', { name: 'Cancel' }))
    // Another version may be well.
    rerender(<MemoryRouter><AppFrame app={APP('tally', { version: 9 }) as never} /></MemoryRouter>)
    expect(screen.queryByText(/does not work/)).toBeNull()
  })
})

/** Demido's bridge as the core gives it to an app (`apps.rs`), in a page of its own. */
function pageOf(kept: unknown) {
  const [bridge, box, faults] = ['BRIDGE', 'BOX', 'FAULTS'].map((name) => new RegExp(`pub const ${name}: &str = r#"([\\s\\S]*?)"#;`).exec(source)![1]!)
  const asked: { id: number; method?: string; params?: Record<string, unknown>; fault?: string }[] = [], hears: Record<string, ((e: object) => void)[]> = {}
  const parent = { postMessage: (m: (typeof asked)[number]) => { asked.push(m) } }
  const page: Record<string, unknown> = { parent, addEventListener: (kind: string, act: (e: object) => void) => { (hears[kind] ??= []).push(act) } }
  new Function('window', 'parent', 'addEventListener', bridge.replace('__BOX__', box).replace('__FAULTS__', faults).replace('__KEPT__', JSON.stringify(kept)))(page, parent, page.addEventListener)
  return {
    asked: () => asked.splice(0).filter((m) => m.method !== 'hello'),
    answer: async (id: number) => { hears.message!.forEach((act) => act({ source: parent, data: { demido: 1, id } })); await new Promise((r) => setTimeout(r)) },
    tell: (kind: string, e: object) => hears[kind]!.forEach((act) => act(e)),
    run: (code: string) => JSON.parse(new Function('localStorage', 'sessionStorage', `return JSON.stringify(${code})`)(page.localStorage, page.sessionStorage) as string) as unknown,
  }
}

describe('what an app keeps the browser’s way', () => {
  it('is there at first, and is used as in any browser', () => {
    const p = pageOf([['count', '3']])
    expect(p.run(`[localStorage.getItem('count'), localStorage.count, localStorage.none, localStorage.getItem('none'), localStorage.length, 'count' in localStorage, Object.keys(localStorage)]`)).toEqual(['3', '3', null, null, 1, true, ['count']])
    expect(p.run(`(() => { localStorage.a = 1; localStorage['b'] = { }; delete localStorage.count; return [localStorage.a, localStorage.b, localStorage.key(0), localStorage.length, sessionStorage.length, String(localStorage), localStorage.hasOwnProperty('a')] })()`)).toEqual(['1', '[object Object]', 'a', 2, 0, '[object Object]', true])
    expect(p.asked().map((m) => [m.method, m.params])).toEqual([['storage.set', { key: 'a', value: '1' }], ['storage.set', { key: 'b', value: '[object Object]' }], ['storage.remove', { key: 'count' }]])
  })

  it('works, and is not kept, where the person did not allow it', () => {
    const p = pageOf(null)
    expect(p.run(`(() => { localStorage.setItem('a', 'x'); return localStorage.getItem('a') })()`)).toBe('x')
    expect(p.asked()).toEqual([])
  })

  it('and what a page does not catch is told, a few times and no more', () => {
    const p = pageOf([])
    p.tell('error', { message: 'ResizeObserver loop completed with undelivered notifications.' })
    p.tell('unhandledrejection', { reason: { message: 'There is no model to ask' } })
    for (let i = 0; i < 50; i++) p.tell('error', { message: 'Uncaught TypeError: x is null' })
    expect(p.asked().map((m) => m.fault)).toEqual(['There is no model to ask', ...Array(4).fill('TypeError: x is null')])
  })
})
