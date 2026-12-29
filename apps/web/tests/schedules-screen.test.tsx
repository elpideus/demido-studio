/* Schedules: what is on, paused or went wrong, one of them with its runs, and making, changing and stopping one. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation, useNavigate, type NavigateFunction } from 'react-router'
import { useLocal } from '@/data/local-models'
import { useReal, type CoreSession } from '@/data/real-sessions'
import type { Run, Schedule } from '@/data/schedules'
import { useToasts } from '@/data/toasts'
import { feature } from '@/features/schedules'
import { after, comes, comesShort, gathered, standing, timeOf, wrongIn } from '@/features/schedules/words'
import { TooltipProvider } from '@/ui'
import { BREAKS, FakeCore, settle } from './fake-core'

const HOUR = 3_600_000
const run = (id: string, more: Partial<Run> = {}): Run => ({ id, schedule_id: 'a', due_at: 1, started_at: Date.now() - HOUR, ended_at: Date.now() - HOUR + 65_000, state: 'done', late: false, by_hand: false, message_id: `m${id}`, note: `Note ${id}`, ...more })
const schedule = (id: string, what: string, more: Partial<Schedule> = {}): Schedule => ({
  id, session_id: `s-${id}`, what, said: what, when: { kind: 'daily', at: '07:00' }, when_said: 'Every day at 07:00', watch: null, watch_said: null, state: 'on', paused_why: null, next_at: Date.now() + 5 * 60_000,
  last_run_at: null, waits_since: null, waits_for: null, failures: 0, watched: null, limit_month_usd: null, created_at: 1, updated_at: 1, model: 'small', last_run: null, ...more,
})
const session = (id: string, more: Partial<CoreSession> = {}) => ({ id, title: id, model: 'small', thinking: 'off', created_at: 1, updated_at: 1, messages: 1, ...more }) as CoreSession

let core: FakeCore, all: Schedule[], runs: Run[]
beforeEach(() => {
  core = new FakeCore()
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(1400)
  useToasts.setState({ toasts: [] })
  useLocal.setState({ list: { models: [{ id: 'small', state: 'loaded' }] } as never })
  all = [schedule('a', 'Watch the herons', { when: { kind: 'every', minutes: 60 }, when_said: 'Every hour' }), schedule('b', 'Water the leeks'), schedule('p', 'Count the eggs', { state: 'paused', paused_why: 'Paused by you.', next_at: null })]
  runs = []
  useReal.setState({ list: all.map((s) => session(s.session_id)) })
  core.reply('GET', /^\/schedules$/, () => all)
  core.reply('GET', /^\/schedules\/[^/]+$/, (_, path) => ({ schedule: all.find((s) => path.endsWith(s.id)), runs, running: false }))
  core.reply('GET', /\/made$/, () => [])
  core.reply('PATCH', /^\/schedules\//, () => all[0])
  core.reply('PATCH', /^\/sessions\//, () => session('s-a'))
})

let at: ReturnType<typeof useLocation>, to: NavigateFunction
function Where() { at = useLocation(); to = useNavigate(); return null }
async function show(path = '/schedules') {
  render(<TooltipProvider><MemoryRouter initialEntries={[path]}><Where /><Routes><Route path="/schedules/*" element={<feature.Page />} /><Route path="*" element={null} /></Routes></MemoryRouter></TooltipProvider>)
  await settle(20)
}
const title = () => screen.getByRole('heading', { level: 1 }).textContent
const names = () => [...document.querySelectorAll<HTMLElement>('.scr__side .d-row[data-item]')].map((i) => i.dataset.item).filter((n) => all.some((s) => s.what === n))
const place = (name: string) => fireEvent.click(document.querySelector(`.scr__side [data-item="${name}"]`)!)
const press = async (name: string | RegExp, inside: HTMLElement = document.body) => { fireEvent.click(within(inside).getAllByRole('button', { name })[0]!); await settle(20) }
const toastOf = (text: RegExp) => useToasts.getState().toasts.find((t) => text.test(t.text))!

describe('the Schedules screen', () => {
  it('shows the one its address asks for, and finds each by what it does and when', async () => {
    await show('/schedules/b')
    expect([names(), title()]).toEqual([['Watch the herons', 'Water the leeks', 'Count the eggs'], 'Water the leeks'])
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'every hour' } })
    expect(names()).toEqual(['Watch the herons'])
    await act(async () => { await to('/schedules/b', { state: { asked: 2 } }) })
    expect([names().length, title()]).toEqual([3, 'Water the leeks'])
  })
  it('says so when the one asked for is gone', async () => {
    await show('/schedules/none')
    expect(screen.getByText('This schedule is not here now')).toBeTruthy()
  })
  it('has places for those that are on, paused and went wrong', async () => {
    all[1] = schedule('b', 'Water the leeks', { last_run: run('1', { state: 'failed', note: 'The tap is shut.' }) })
    await show()
    place('Paused')
    expect(names()).toEqual(['Count the eggs'])
    place('Went wrong')
    expect(names()).toEqual(['Water the leeks'])
    place('On')
    expect(names()).toEqual(['Watch the herons', 'Water the leeks'])
  })
  it('says since when one that runs once waits, and what for', async () => {
    all[1] = schedule('b', 'Water the leeks', { when: { kind: 'once', at_ms: 1 }, next_at: 1, waits_since: new Date().setHours(0, 5, 0, 0), waits_for: 'The server its model is on does not answer.' })
    await show('/schedules/b')
    expect(document.querySelector('.scr__main')!.textContent).toMatch(/Due since 00:05\. It runs as soon as it can.*The server its model is on does not answer\./)
    expect(screen.getByText('Start that server, or give it another model.')).toBeTruthy()
    act(() => core.news.tells('schedule.started', 'b')); await settle(20)
    expect(document.querySelector('.scr__main')!.textContent).toMatch(/Running now/)
    act(() => core.news.tells('schedule.waiting', 'b', { for: 'the server' })); await settle(20)
    expect(document.querySelector('.scr__main')!.textContent).not.toMatch(/Running now/)
  })
  it('says what went wrong and what to do, and leads to the answer in its session', async () => {
    const failed = run('1', { state: 'failed', note: 'The run took longer than 30 minutes.' })
    all[1] = schedule('b', 'Water the leeks', { last_run: failed }); runs = [failed]
    await show('/schedules/b')
    const told = document.querySelector<HTMLElement>('.sch-start .d-signal')!
    expect(told.textContent).toContain('The run took longer than 30 minutes.')
    expect(told.textContent).toContain('Ask for less in one run')
    await press('Open its session', told)
    expect([at.pathname, (at.state as { at: string }).at]).toEqual(['/sessions/s-b', 'm1'])
  })
  it('names its model, and never shows the id', async () => {
    useReal.setState({ list: [session('s-a', { model: 'anthropic/claude-sonnet-5-6' })] })
    await show('/schedules/a')
    expect(document.querySelector('.scr')!.textContent).toContain('Claude Sonnet 5.6')
    expect(document.querySelector('.scr')!.textContent).not.toContain('claude-sonnet-5-6')
  })
  it('pauses with a way back', async () => {
    await show('/schedules/a')
    await press('Pause')
    expect(core.last('PATCH', /^\/schedules\/a$/).body).toEqual({ state: 'paused' })
    await act(async () => toastOf(/^Paused/).action!.run())
    expect(core.last('PATCH', /^\/schedules\/a$/).body).toEqual({ state: 'on' })
  })
  it('shows the last run whole, what it changed, and those with nothing new in one line', async () => {
    runs = [run('1'), ...['2', '3', '4'].map((id) => run(id, { state: 'quiet', note: 'Nothing new.' })), run('5')]
    core.reply('GET', /\/m1\/made$/, () => [{ n: 1, said: 'Wrote eggs.md', undone: false, can_undo: true }])
    await show('/schedules/a')
    const rows = () => [...document.querySelectorAll('.sch-run .d-row__title')].map((r) => r.textContent)
    expect(rows()).toEqual(['Note 1', 'Nothing new, 3 times', 'Note 5'])
    expect(document.querySelector('.sch-made')!.textContent).toContain('Wrote eggs.md')
    await press(/Nothing new, 3 times/)
    expect(rows()).toHaveLength(5)
    await press('Read all of it')
    expect(at.pathname).toBe('/sessions/s-a')
  })
  it('sends only what was changed, the model to its session', async () => {
    useLocal.setState({ list: { models: [{ id: 'small', state: 'loaded' }, { id: 'large', state: 'unloaded' }] } as never })
    await show('/schedules/b')
    await press('Change…')
    const dialog = screen.getByRole('dialog')
    fireEvent.change(within(dialog).getByLabelText('At what time'), { target: { value: '6.30' } })
    await press('Save', dialog)
    expect(core.last('PATCH', /^\/schedules\/b$/).body).toEqual({ when: { kind: 'daily', at: '06:30' } })
    expect(core.all('PATCH', /^\/sessions\//)).toHaveLength(0)
    await act(async () => toastOf(/^Changed/).action!.run())
    expect(core.last('PATCH', /^\/schedules\/b$/).body).toEqual({ when: { kind: 'daily', at: '07:00' } })
  })
  it('asks a finished one for a new time before it runs again', async () => {
    all = [schedule('a', 'Call the vet', { when: { kind: 'once', at_ms: 1 }, when_said: 'Once', state: 'done', next_at: null })]
    await show('/schedules/a')
    await press('Run it again…')
    await press('Save', screen.getByRole('dialog'))
    const sent = core.last('PATCH', /^\/schedules\/a$/).body as { state: string; when: { at_ms: number } }
    expect(sent.state).toBe('on')
    expect(sent.when.at_ms).toBeGreaterThan(Date.now())
  })
  it('makes one from a sentence, as it was understood, and opens it', async () => {
    all = []
    core.reply('POST', /^\/schedules\/understand$/, () => ({ what: 'Feed the cat', when: { kind: 'daily', at: '08:00' }, when_said: 'Every day at 08:00', watch: null, watch_said: null, notes: [] }))
    core.reply('POST', /^\/schedules$/, () => { all = [schedule('n', 'Feed the cat')]; return all[0] })
    await show()
    await press('New schedule', document.querySelector<HTMLElement>('.scr__main')!)
    fireEvent.change(screen.getByLabelText('What should happen, and when'), { target: { value: 'Feed the cat every day at 8' } })
    await settle(420)
    await press('Make the schedule')
    expect(core.last('POST', /^\/schedules$/).body).toMatchObject({ said: 'Feed the cat every day at 8', what: 'Feed the cat', when: { kind: 'daily', at: '08:00' }, model: 'small', limit_month_usd: null })
    expect([at.pathname, title()]).toEqual(['/schedules/n', 'Feed the cat'])
  })
  it('deletes only after a yes', async () => {
    core.reply('DELETE', /^\/schedules\/b$/, () => { const [gone] = all.splice(1, 1); return gone })
    await show('/schedules/b')
    fireEvent.contextMenu(document.querySelector('.scr__side [data-item="Water the leeks"]')!); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete…' })); await settle(20)
    expect(core.all('DELETE', /./)).toHaveLength(0)
    await press('Delete', screen.getByRole('dialog'))
    expect([at.pathname, names()]).toEqual(['/schedules', ['Watch the herons', 'Count the eggs']])
  })
  it('says that they could not be read, and tries again', async () => {
    let broken = true
    core.reply('GET', /^\/schedules$/, () => (broken ? BREAKS : all))
    await show()
    broken = false
    await press('Try again')
    expect(names()).toHaveLength(3)
  })
})

describe('the words of a schedule', () => {
  const now = new Date(2026, 11, 29, 12, 0).getTime(), on = (day: number, hour: number) => new Date(2026, 11, day, hour, 0).getTime()
  it('says when it comes, always with a clock of 24 hours', () => {
    expect([now + 20 * 60_000, on(29, 19), on(30, 7), on(32, 7), on(45, 9)].map((t) => comes(t, now))).toEqual(['in 20 minutes', 'today at 19:00', 'tomorrow at 07:00', 'on Friday at 07:00', 'on 14 January 2027 at 09:00'])
    expect([on(29, 19), on(30, 7), on(32, 7)].map((t) => comesShort(t, now))).toEqual(['19:00', 'Tomorrow', 'Fri'])
  })
  it('knows the runs after the next one', () => {
    expect(after({ kind: 'weekly', days: [3, 5], at: '07:00' }, on(30, 7), 2)).toEqual([on(32, 7), on(37, 7)])
    expect(after({ kind: 'every', minutes: 30 }, now, 2)).toEqual([now + 30 * 60_000, now + 60 * 60_000])
    expect(after({ kind: 'once', at_ms: now }, now)).toEqual([])
  })
  it('reads a time as people type it', () => {
    expect(['7', '7:30', '19.30', '730', '24', '7:60', 'noon'].map(timeOf)).toEqual(['07:00', '07:30', '19:30', '07:30', null, null, null])
  })
  it('says why a rule cannot be kept', () => {
    expect([wrongIn({ kind: 'every', minutes: 5 }), wrongIn({ kind: 'weekly', days: [], at: '07:00' }), wrongIn({ kind: 'once', at_ms: now - 1 }, now), wrongIn({ kind: 'daily', at: '07:00' })].map(Boolean)).toEqual([true, true, true, false])
  })
  it('does not call wrong what the person paused', () => {
    const failed = run('1', { state: 'failed' })
    expect(standing(schedule('a', 'x', { state: 'paused', paused_why: 'Paused by you.', last_run: failed }), false).wrong).toBeUndefined()
    expect(standing(schedule('a', 'x', { state: 'paused', paused_why: 'It failed five times.' }), false).wrong).toBe('It failed five times.')
    expect(standing(schedule('a', 'x', { last_run: failed }), false).wrong).toBe('Note 1')
  })
  it('gathers three or more runs with nothing new, and leaves two', () => {
    const quiet = (id: string) => run(id, { state: 'quiet' })
    expect(gathered([quiet('1'), quiet('2'), run('3'), quiet('4'), quiet('5'), quiet('6')]).map((g) => (Array.isArray(g) ? g.length : g.id))).toEqual(['1', '2', '3', 3])
  })
})
