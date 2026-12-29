/* The list of sessions and what stands around a conversation: where each session stands, groups and days, the search, the
   menus, the details, and how a run of steps is told. */
import { beforeAll, beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { look } from '@/data/core'
import { useNow } from '@/data/desk'
import { startSessions, useReal, type CoreSession, type CoreStep, type SessionDetail } from '@/data/real-sessions'
import { Sessions } from '@/features/sessions'
import { stepSaid, stepsSaid } from '@/features/sessions/said'
import { dayGroup, shortCount, shortSize, shortTime } from '@/ui/format'
import { FakeCore, settle } from './fake-core'

let core: FakeCore
const DAY = 86_400_000
const session = (id: string, more: Partial<CoreSession> = {}): CoreSession => ({ id, title: `Session ${id}`, model: 'small', thinking: 'off', created_at: 1, updated_at: Date.now(), messages: 2, ...more })
const detail = (s: CoreSession): SessionDetail => ({ session: s, messages: [], instructions: '', answering: false, thinking_choices: ['low', 'high'], summaries: [], context: { used: 250, limit: 1000, compact_at: 900, auto: true }, tasks: [], changes: [], tools_told: 'search_web' } as SessionDetail)
let all: CoreSession[] = []
const show = async (sessions: CoreSession[], at = `/sessions/${sessions[0]?.id ?? ''}`) => {
  all = sessions
  useReal.setState({ list: all, open: {} })
  render(<MemoryRouter initialEntries={[at]}><Routes><Route path="/sessions/*" element={<Sessions />} /></Routes></MemoryRouter>)
  await settle(20)
}
const row = (name: string) => screen.getByRole('link', { name: new RegExp(`^${name}|${name}`) }).closest<HTMLElement>('.d-item')!
const under = (name: string) => row(name).querySelector('.d-row__sub')?.textContent
const press = async (el: Element) => { await act(async () => { fireEvent.pointerDown(el); fireEvent.mouseDown(el); fireEvent.click(el) }); await settle(20) }

beforeAll(() => { core = new FakeCore(); return look().then(() => startSessions()) })
beforeEach(() => {
  core = new FakeCore()
  localStorage.clear()
  core.reply('GET', /^\/sessions$/, () => all)
  core.reply('GET', /^\/sessions\/groups$/, () => useReal.getState().groups)
  core.reply('GET', /^\/sessions\/naming$/, () => ({ running: false, done: 0, of: 0 }))
  core.reply('GET', /^\/sessions\/[a-z]$/, (_, path) => detail(all.find((s) => s.id === path.split('/')[2])!))
  core.reply('GET', /artifacts$/, () => [])
  useReal.setState({ groups: [], naming: { running: false, done: 0, of: 0 }, unread: {}, writing: {}, working: {} })
  useNow.setState({ now: null, doing: {}, phase: {} })
})

describe('the list', () => {
  it('says the last thing said in each, and whose words they are', async () => {
    await show([
      session('a', { last: { role: 'assistant', state: 'done', text: 'It is 89 euros today.' } }),
      session('b', { last: { role: 'user', state: 'done', text: 'And tomorrow?' } }),
      session('c', { last: { role: 'assistant', state: 'failed', text: 'The disk was full.' } }),
      session('d', { last: null }),
    ])
    expect(under('Session a')).toBe('It is 89 euros today.')
    expect(under('Session b')).toBe('You: And tomorrow?')
    expect(row('Session c').querySelector('[data-glyph="task-failed"]')).toBeTruthy()
    expect(under('Session c')).toBe('The disk was full.')
    expect(under('Session d')).toBeUndefined()
  })

  it('says what is being done now instead, and what waits for the person', async () => {
    await show([session('a', { last: { role: 'user', state: 'done', text: 'Go' } }), session('b', { last: { role: 'user', state: 'done', text: 'Go' } })])
    act(() => useNow.setState({
      now: { working: [{ session: 'a', title: '', model: 'small', waits: false }, { session: 'b', title: '', model: 'small', waits: true }], needs: [], recent: [] } as never,
      doing: { a: { tool: 'read_file', args: { path: 'notes.md' }, result: '', state: 'running', took_ms: 0 } },
    }))
    expect(under('Session a')).toBe('Reading notes.md')
    expect(under('Session b')).toBe('Waits for your answer')
  })

  it('is in the groups of the person first, then by day', async () => {
    useReal.setState({ groups: [{ id: 'g', name: 'Home', open: true, position: 1 }] })
    await show([session('a'), session('b', { group_id: 'g' }), session('c', { updated_at: Date.now() - 40 * DAY })])
    const order = [...document.querySelectorAll('.scr__side .d-group, .scr__side .d-row')].map((e) => e.querySelector('.d-group__name, .d-group__fold span:last-child, .d-row__title')?.textContent)
    expect(order).toEqual(['Home', 'Session b', 'Today', 'Session a', 'Earlier', 'Session c'])
  })

  it('shows the pinned ones first, once each, and pins from the menu', async () => {
    useReal.setState({ groups: [{ id: 'g', name: 'Home', open: true, position: 1 }] })
    core.reply('PATCH', /^\/sessions\/[a-z]$/, () => ({}))
    await show([session('a'), session('b', { group_id: 'g', pinned: true }), session('c', { pinned: true, updated_at: Date.now() - 40 * DAY })])
    const order = [...document.querySelectorAll('.scr__side .d-group, .scr__side .d-row')].map((e) => e.querySelector('.d-group__name, .d-group__fold span:last-child, .d-row__title')?.textContent)
    expect(order).toEqual(['Pinned', 'Session b', 'Session c', 'Home', 'Today', 'Session a'])
    expect(screen.getByText('Its sessions are pinned, at the top.')).toBeTruthy()
    await press(screen.getByRole('button', { name: 'More for Session a' }))
    await press(await screen.findByRole('menuitem', { name: 'Pin to the top' }))
    expect(core.last('PATCH', /sessions\/a$/).body).toEqual({ pinned: true })
    await press(screen.getByRole('button', { name: 'More for Session b' }))
    await press(await screen.findByRole('menuitem', { name: 'Unpin' }))
    expect(core.last('PATCH', /sessions\/b$/).body).toEqual({ pinned: false })
  })

  it('takes a dropped session out of the pinned ones, and pins one dropped there', async () => {
    useReal.setState({ groups: [{ id: 'g', name: 'Home', open: true, position: 1 }] })
    core.reply('PATCH', /^\/sessions\/[a-z]$/, () => ({}))
    await show([session('a'), session('b', { pinned: true })])
    const drop = async (id: string, on: string) => {
      const dataTransfer = { types: ['application/x-demido-session'], getData: () => id, dropEffect: '' }
      const place = screen.getByText(on).closest('.sess__group')!
      await act(async () => { fireEvent.dragOver(place, { dataTransfer }); fireEvent.drop(place, { dataTransfer }) })
      await settle(20)
    }
    await drop('b', 'Home')
    expect(core.last('PATCH', /sessions\/b$/).body).toEqual({ group: 'g', pinned: false })
    await drop('a', 'Pinned')
    expect(core.last('PATCH', /sessions\/a$/).body).toEqual({ pinned: true })
  })

  it('opens and shuts a group through the core, which keeps it', async () => {
    useReal.setState({ groups: [{ id: 'g', name: 'Home', open: true, position: 1 }] })
    core.reply('PATCH', /^\/sessions\/groups\/g$/, () => ({}))
    await show([session('a'), session('b', { group_id: 'g' })])
    await press(screen.getByRole('button', { name: 'Home' }))
    expect(core.last('PATCH', /groups\/g$/).body).toEqual({ open: false })
  })

  it('draws a long list in parts', async () => {
    await show(Array.from({ length: 400 }, (_, i) => session(`s${i}`)), '/sessions/s0')
    expect(document.querySelectorAll('.scr__side .d-row').length).toBeLessThan(150)
  })

  it('offers what was said when a name is not found', async () => {
    core.reply('GET', /^\/sessions\/search/, () => [])
    await show([session('a')])
    fireEvent.change(screen.getByRole('searchbox', { name: 'Search sessions' }), { target: { value: 'sweater' } })
    await settle(400)
    expect(screen.getByText('Nothing found')).toBeTruthy()
    await press(screen.getByRole('button', { name: 'Search what was said' }))
    await settle(400)
    expect(core.all('GET', /search.*inside=true/).length + core.all('GET', /search.*said=true/).length).toBeGreaterThan(0)
  })
})

describe('around a conversation', () => {
  it('has one name, with what can be done with the session behind it', async () => {
    await show([session('a', { tags: ['shopping', 'monitor'] })])
    expect(screen.getAllByRole('heading', { level: 1 }).map((h) => h.textContent)).toEqual(['Session a'])
    expect(screen.getByRole('button', { name: /^Tags: shopping, monitor/ })).toBeTruthy()
    await press(screen.getByRole('button', { name: 'What to do with “Session a”' }))
    expect((await screen.findAllByRole('menuitem')).map((i) => i.textContent)).toEqual(['Pin to the top of the list', 'Rename…', 'Tags…', 'What the model is told', 'Delete the session…'])
  })

  it('shows more about it at the side, and changes it from there', async () => {
    core.reply('PATCH', /^\/sessions\/a$/, () => session('a'))
    await show([session('a')])
    const details = within(screen.getByRole('complementary', { name: 'Details' }))
    expect(details.getByText('25%')).toBeTruthy()
    await press(details.getByRole('button', { name: 'Thinking: Off' }))
    await press(await screen.findByRole('menuitemcheckbox', { name: 'High' }))
    expect(core.last('PATCH', /^\/sessions\/a$/).body).toEqual({ thinking: 'high' })
  })

  it('gives the side to the browser or the files when one is open', async () => {
    await show([session('a')])
    await press(within(screen.getByRole('main')).getByRole('button', { name: 'Files' }))
    expect(screen.queryByRole('complementary', { name: 'Details' })).toBeNull()
    expect(screen.getByRole('complementary', { name: 'Files' })).toBeTruthy()
  })
})

describe('steps, in words', () => {
  const step = (tool: string, state: CoreStep['state'], args: Record<string, unknown> = {}): CoreStep => ({ tool, args, result: '', state, took_ms: 0 })
  it('says what is done, being done, waiting and not done, each as it is', () => {
    const at = (state: CoreStep['state']) => stepSaid(step('write_file', state, { path: 'plan.md' }))
    expect(at('done')).toBe('Wrote plan.md')
    expect(at('running')).toBe('Writing plan.md')
    expect(at('waiting')).toBe('Wants to write plan.md')
    expect(at('failed')).toBe('Could not write plan.md')
    expect(stepSaid(step('run_command', 'failed', { command: 'make' }))).toBe('Ran make')
    expect(stepSaid(step('mcp__demido__read_page', 'running', { url: 'a.example' }))).toBe('Reading a.example')
    expect(stepSaid(step('their_own_tool', 'running', { x: 1 }))).toBe('their own tool 1')
  })
  it('tells a run of them in one line', () => {
    expect(stepsSaid([step('list_files', 'done'), step('read_file', 'done'), step('Read', 'done'), step('run_command', 'failed'), step('their_own', 'done')])).toBe('Looked through the folder, read 2 files, ran 1 program, did 1 other thing')
    expect(stepsSaid([step('x', 'done'), step('y', 'done')])).toBe('Used 2 tools')
  })
})

describe('times and sizes, short', () => {
  const now = new Date(2026, 11, 29, 14, 30).getTime()
  it('gives the hour, the day or the date', () => {
    expect(shortTime(new Date(2026, 11, 29, 9, 5).getTime(), now)).toBe('09:05')
    expect(shortTime(new Date(2026, 11, 28, 23, 59).getTime(), now)).toBe('Mon')
    expect(shortTime(new Date(2026, 11, 3).getTime(), now)).toBe('3 Dec')
    expect(shortTime(new Date(2025, 11, 3).getTime(), now)).toBe('3 Dec 2025')
    expect(dayGroup(new Date(2026, 11, 28, 23, 59).getTime(), now)).toBe('Yesterday')
  })
  it('gives sizes and counts in few letters', () => {
    expect([812, 1200, 340 * 1024 ** 2, 2.5 * 1024 ** 3].map(shortSize)).toEqual(['812 B', '1.2 KB', '340 MB', '2.5 GB'])
    expect([812, 9412, 32_768, 1_200_000].map(shortCount)).toEqual(['812', '9.4k', '33k', '1.2M'])
  })
})
