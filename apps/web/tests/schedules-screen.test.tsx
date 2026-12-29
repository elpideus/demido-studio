/* Schedules: what is on, paused or went wrong, one of them with its runs, and making, changing and stopping one. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation, useNavigate, type NavigateFunction } from 'react-router'
import { useLocal } from '@/data/local-models'
import { useReal, type CoreSession } from '@/data/real-sessions'
import { startSchedules, whenFromNow, type Run, type Schedule } from '@/data/schedules'
import { useToasts } from '@/data/toasts'
import { feature } from '@/features/schedules'
import { after, comes, comesShort, gathered, shortIn, standing, toCome, wrongIn, advice } from '@/features/schedules/words'
import { TooltipProvider } from '@/ui'
import { BREAKS, FakeCore, settle } from './fake-core'

const HOUR = 3_600_000
const run = (id: string, more: Partial<Run> = {}): Run => ({ id, schedule_id: 'a', due_at: 1, started_at: Date.now() - HOUR, ended_at: Date.now() - HOUR + 65_000, state: 'done', late: false, by_hand: false, message_id: `m${id}`, note: `Note ${id}`, why: null, ...more })
const schedule = (id: string, what: string, more: Partial<Schedule> = {}): Schedule => ({
  id, session_id: `s-${id}`, what, said: what, when: { kind: 'daily', at: '07:00' }, when_said: 'Every day at 07:00', watch: null, watch_said: null, state: 'on', paused_why: null, paused_kind: null, next_at: Date.now() + 5 * 60_000,
  last_run_at: null, waits_since: null, waits_for: null, waits_kind: null, ends_at: null, most_runs: null, runs_done: 0, skipped_at: null, tell: 'all', gives: [], only_new: false, deleted_at: null, spent_month_usd: 0, failures: 0, watched: null, limit_month_usd: null, created_at: 1, updated_at: 1, model: 'small', last_run: null, ...more,
})
const session = (id: string, more: Partial<CoreSession> = {}) => ({ id, title: id, model: 'small', thinking: 'off', created_at: 1, updated_at: 1, messages: 1, ...more }) as CoreSession

let core: FakeCore, all: Schedule[], gone: Schedule[], runs: Run[], more: boolean
beforeEach(() => {
  core = new FakeCore()
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(1400)
  useToasts.setState({ toasts: [] })
  useLocal.setState({ list: { models: [{ id: 'small', state: 'loaded' }] } as never })
  all = [schedule('a', 'Watch the herons', { when: { kind: 'every', minutes: 60 }, when_said: 'Every hour' }), schedule('b', 'Water the leeks'), schedule('p', 'Count the eggs', { state: 'paused', paused_why: 'Paused by you.', paused_kind: 'you', next_at: null })]
  gone = []
  runs = []
  more = false
  useReal.setState({ list: all.map((s) => session(s.session_id)) })
  core.reply('GET', /^\/schedules$/, () => all)
  core.reply('GET', /^\/schedules\/[^/]+$/, (_, path) => (path.endsWith('/deleted') ? gone : { schedule: all.find((s) => path.endsWith(s.id)), runs, more, running: false }))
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
    all[1] = schedule('b', 'Water the leeks', { when: { kind: 'once', at_ms: 1 }, next_at: 1, waits_since: new Date().setHours(0, 5, 0, 0), waits_for: 'The server its model is on does not answer.', waits_kind: 'server' })
    await show('/schedules/b')
    expect(document.querySelector('.scr__main')!.textContent).toMatch(/Due since 00:05\. It runs as soon as it can.*The server its model is on does not answer\./)
    expect(screen.getByText('Start that server, or give it another model.')).toBeTruthy()
    act(() => core.news.tells('schedule.started', 'b')); await settle(20)
    expect(document.querySelector('.scr__main')!.textContent).toMatch(/Running now/)
    act(() => core.news.tells('schedule.waiting', 'b', { for: 'the server' })); await settle(20)
    expect(document.querySelector('.scr__main')!.textContent).not.toMatch(/Running now/)
  })
  it('says what went wrong and what to do, and leads to the answer in its session', async () => {
    const failed = run('1', { state: 'failed', why: 'time', note: 'The run took longer than 30 minutes.' })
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
    core.reply('POST', /^\/schedules\/understand$/, () => ({ what: 'Feed the cat', when: { kind: 'daily', at: '08:00' }, when_said: 'Every day at 08:00', watch: null, watch_said: null, ends_at: null, gives: [], notes: [] }))
    core.reply('POST', /^\/schedules$/, () => { all = [schedule('n', 'Feed the cat')]; return all[0] })
    await show()
    await press('New schedule', document.querySelector<HTMLElement>('.scr__main')!)
    fireEvent.change(screen.getByLabelText('What should happen, and when'), { target: { value: 'Feed the cat every day at 8' } })
    await settle(420)
    await press('Make the schedule')
    expect(core.last('POST', /^\/schedules$/).body).toMatchObject({ said: 'Feed the cat every day at 8', what: 'Feed the cat', when: { kind: 'daily', at: '08:00' }, model: 'small', limit_month_usd: null })
    expect([at.pathname, title()]).toEqual(['/schedules/n', 'Feed the cat'])
  })
  it('deletes at once, and brings it back with Undo or from its own place', async () => {
    core.reply('DELETE', /^\/schedules\/b$/, () => { const [b] = all.splice(1, 1); gone = [{ ...b!, deleted_at: Date.now() - 3 * 86_400_000 }]; return b })
    core.reply('POST', /^\/schedules\/b\/restore$/, () => { const [b] = gone.splice(0); all.push({ ...b!, deleted_at: null }); return b })
    await show('/schedules/b')
    fireEvent.contextMenu(document.querySelector('.scr__side [data-item="Water the leeks"]')!); await settle(20)
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' })); await settle(20)
    expect([at.pathname, names()]).toEqual(['/schedules', ['Watch the herons', 'Count the eggs']])
    await act(async () => toastOf(/^Deleted/).action!.run()); await settle(20)
    expect([at.pathname, names()]).toEqual(['/schedules/b', ['Watch the herons', 'Count the eggs', 'Water the leeks']])
    gone = [{ ...all.pop()!, deleted_at: Date.now() - 3 * 86_400_000 }]
    act(() => core.news.tells('schedule.deleted', 'b')); await settle(20)
    place('Deleted')
    fireEvent.click(document.querySelector('.scr__side [data-item="Water the leeks"]')!); await settle(20)
    expect(document.querySelector('.scr__main')!.textContent).toMatch(/It can be brought back with its runs for 27 more days/)
    await press('Bring it back', document.querySelector<HTMLElement>('.scr__main')!)
    expect([title(), names()]).toEqual(['Water the leeks', ['Watch the herons', 'Count the eggs', 'Water the leeks']])
  })
  it('leaves out the next run, and takes it back in', async () => {
    const next = Date.now() + 5 * HOUR
    core.reply('POST', /\/skip$/, () => { all[1] = schedule('b', 'Water the leeks', { skipped_at: next, next_at: next + 24 * HOUR }); return all[1] })
    core.reply('DELETE', /\/skip$/, () => { all[1] = schedule('b', 'Water the leeks'); return all[1] })
    await show('/schedules/b')
    await press('Leave out the next run')
    expect(toastOf(/^Left out: Water the leeks/)).toBeTruthy()
    act(() => core.news.tells('schedule.skipped', 'b')); await settle(20)
    expect(document.querySelector('.scr__main')!.textContent).toMatch(/You left out the run (today|tomorrow) at/)
    await press('Take it back in')
    expect(core.all('DELETE', /^\/schedules\/b\/skip$/)).toHaveLength(1)
  })
  it('reads further back in its runs, in steps', async () => {
    runs = [run('9'), run('8')]; more = true
    core.reply('GET', /\/runs\?before=8$/, () => ({ runs: [run('7'), run('6')], more: false }))
    await show('/schedules/a')
    await press('Show earlier runs')
    expect([...document.querySelectorAll('.sch-run .d-row__title')].map((r) => r.textContent)).toEqual(['Note 9', 'Note 8', 'Note 7', 'Note 6'])
    expect(screen.queryByText('Show earlier runs')).toBeNull()
  })
  it('begins from a ready-made one, whose open words are to be written first', async () => {
    all = []
    core.reply('POST', /^\/schedules$/, () => { all = [schedule('n', 'News')]; return all[0] })
    await show()
    await press(/News on something I follow/)
    const dialog = screen.getByRole('dialog'), make = () => within(dialog).getByRole<HTMLButtonElement>('button', { name: 'Make the schedule' })
    expect(make().disabled).toBe(true)
    expect(dialog.textContent).toContain('Write what belongs in [what you follow] first.')
    fireEvent.change(within(dialog).getByLabelText('What to do'), { target: { value: 'News about herons.' } })
    expect(make().disabled).toBe(false)
    await press('Make the schedule')
    expect(core.last('POST', /^\/schedules$/).body).toMatchObject({ what: 'News about herons.', when: { kind: 'daily', at: '08:00' }, gives: [], tell: 'all', ends_at: null, most_runs: null })
    expect(core.all('POST', /understand$/)).toHaveLength(0)
  })
  it('makes one that is given the mail, several times a day, for so many runs, and tells only of trouble', async () => {
    all = []
    core.reply('GET', /^\/email\/accounts$/, () => [{ id: 'm1', label: 'Work', address: 'me@example.org' }])
    core.reply('POST', /^\/schedules$/, () => { all = [schedule('n', 'Mail')]; return all[0] })
    await show()
    await press(/My mail, before the day starts/)
    const dialog = screen.getByRole('dialog')
    await press('Another time', dialog)
    fireEvent.click(within(dialog).getByRole('radio', { name: 'So many runs' })); await settle(20)
    fireEvent.change(within(dialog).getByLabelText('How many runs'), { target: { value: '20' } })
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Only what goes wrong' })); await settle(20)
    await press('Make the schedule')
    expect(core.last('POST', /^\/schedules$/).body).toMatchObject({ when: { kind: 'times', at: ['07:30', '18:00'], days: [1, 2, 3, 4, 5] }, gives: [{ kind: 'mail', account: null }], only_new: true, most_runs: 20, ends_at: null, tell: 'trouble' })
  })
  it('asks one that had all its runs for more of them', async () => {
    all = [schedule('a', 'Water the leeks', { state: 'done', next_at: null, most_runs: 10, runs_done: 10 })]
    await show('/schedules/a')
    await press('Run it again…')
    const dialog = screen.getByRole('dialog'), save = () => within(dialog).getByRole<HTMLButtonElement>('button', { name: 'Save' })
    expect(save().disabled).toBe(false)
    fireEvent.click(within(dialog).getByRole('radio', { name: 'So many runs' })); await settle(20)
    expect(dialog.textContent).toContain('It has had 10 runs already. Give a higher number.')
    fireEvent.change(within(dialog).getByLabelText('How many runs'), { target: { value: '15' } })
    await press('Save', dialog)
    expect(core.last('PATCH', /^\/schedules\/a$/).body).toEqual({ most_runs: 15 })
  })
  it('changes what a monitor watches', async () => {
    const watch = { url: 'https://shop.example/tea', price: { kind: 'below' as const, below: 20 } }
    all[1] = schedule('b', 'Watch a price', { watch, watch_said: 'below 20' })
    await show('/schedules/b')
    await press('Change…')
    const dialog = screen.getByRole('dialog')
    fireEvent.change(within(dialog).getByLabelText('The price'), { target: { value: '15,50' } })
    await press('Save', dialog)
    expect(core.last('PATCH', /^\/schedules\/b$/).body).toEqual({ watch: { url: 'https://shop.example/tea', price: { kind: 'below', below: 15.5 } } })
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

describe('what is told of schedules', () => {
  const ran = (more: object) => act(() => core.news.tells('schedule.ran', 'a', { state: 'done', note: 'All well.', what: 'Watch the herons', watch: null, session: 's-a', late: false, paused: false, paused_why: null, tell: 'all', deleted: false, ...more }))
  const told = () => { const all = useToasts.getState().toasts.map((t) => t.text); useToasts.setState({ toasts: [] }); return all }
  it('says no more of one than the person wants, and always that it paused itself', async () => {
    startSchedules()
    await show()
    ran({}); expect(told()).toEqual(['Watch the herons: All well.'])
    ran({ tell: 'trouble' }); expect(told()).toEqual([])
    ran({ tell: 'trouble', state: 'failed' }); expect(told()).toHaveLength(1)
    ran({ tell: 'never', state: 'failed' }); expect(told()).toEqual([])
    ran({ tell: 'never', state: 'failed', paused: true, paused_why: 'It failed three times.' }); expect(told()).toEqual(['Watch the herons: paused itself. It failed three times.'])
    ran({ deleted: true, state: 'failed' }); expect(told()).toEqual([])
  })
  it('says when the work behind them keeps failing, and when it goes on', async () => {
    startSchedules()
    await show()
    act(() => core.news.tells('job.failing', 'schedules', { what: 'Your schedules', problem: 'The disk is full.' }))
    expect(told()).toEqual(['Your schedules: this keeps failing. The disk is full. Demido goes on trying, and says when it works again.'])
    act(() => core.news.tells('job.mended', 'schedules', { what: 'Your schedules' }))
    expect(told()).toEqual(['Your schedules: working again.'])
  })
})

describe('the words of a schedule', () => {
  const now = new Date(2026, 11, 29, 12, 0).getTime(), on = (day: number, hour: number) => new Date(2026, 11, day, hour, 0).getTime()
  it('says when it comes, always with a clock of 24 hours', () => {
    expect([now + 20 * 60_000, on(29, 19), on(30, 7), on(32, 7), on(45, 9)].map((t) => comes(t, now))).toEqual(['in 20 minutes', 'today at 19:00', 'tomorrow at 07:00', 'on Friday at 07:00', 'on 14 January 2027 at 09:00'])
    expect([on(29, 19), on(30, 7), on(32, 7)].map((t) => comesShort(t, now))).toEqual(['19:00', 'Tomorrow', 'Fri'])
  })
  it('says a time to come in one way for every screen', () => {
    expect([now + 20 * 60_000, on(29, 19), on(30, 7), on(32, 7), on(45, 9)].map((t) => whenFromNow(t, now))).toEqual(['in 20 minutes', 'today at 19:00', 'tomorrow at 07:00', 'Fri 1 Jan 2027 at 07:00', 'Thu 14 Jan 2027 at 09:00'])
  })
  it('knows the runs after the next one', () => {
    expect(after({ kind: 'weekly', days: [3, 5], at: '07:00' }, on(30, 7), 2)).toEqual([on(32, 7), on(37, 7)])
    expect(after({ kind: 'every', minutes: 30 }, now, 2)).toEqual([now + 30 * 60_000, now + 60 * 60_000])
    expect(after({ kind: 'once', at_ms: now }, now)).toEqual([])
  })
  it('knows the runs of a month by number, by week and at its end, and of several times a day', () => {
    const at = (month: number, day: number, hour = 9) => new Date(2027, month, day, hour).getTime()
    expect(after({ kind: 'monthly', on: { kind: 'day', day: 31 }, at: '09:00' }, at(0, 31), 2)).toEqual([at(1, 28), at(2, 31)])
    expect(after({ kind: 'monthly', on: { kind: 'weekday', nth: 1, weekday: 1 }, at: '09:00' }, at(1, 1), 2)).toEqual([at(2, 1), at(3, 5)])
    expect(after({ kind: 'monthly', on: { kind: 'weekday', nth: -1, weekday: 5 }, at: '09:00' }, at(0, 29), 1)).toEqual([at(1, 26)])
    expect(after({ kind: 'times', at: ['18:00', '09:00'], days: [] }, at(0, 4), 3)).toEqual([at(0, 4, 18), at(0, 5), at(0, 5, 18)])
  })
  it('says none after the end', () => {
    const s = schedule('a', 'x', { next_at: on(30, 7), ends_at: on(31, 23) })
    expect([toCome(s), toCome({ ...s, ends_at: null, most_runs: 5, runs_done: 3 })]).toEqual([[on(31, 7)], [on(31, 7)]])
    expect(shortIn(on(30, 7))).toBe('Wed 30 Dec, 07:00')
  })
  it('says why a rule cannot be kept', () => {
    expect([wrongIn({ kind: 'every', minutes: 5 }), wrongIn({ kind: 'weekly', days: [], at: '07:00' }), wrongIn({ kind: 'once', at_ms: now - 1 }, now), wrongIn({ kind: 'daily', at: '07:00' }), wrongIn({ kind: 'daily', at: '' }), wrongIn({ kind: 'once', at_ms: NaN }), wrongIn({ kind: 'times', at: ['23:55', '00:05'], days: [] }), wrongIn({ kind: 'times', at: ['08:00', '18:00'], days: [] })].map(Boolean)).toEqual([true, true, true, false, true, true, true, false])
  })
  it('does not call wrong what the person paused', () => {
    const failed = run('1', { state: 'failed' })
    expect(standing(schedule('a', 'x', { state: 'paused', paused_why: 'Paused by you.', paused_kind: 'you', last_run: failed }), false).wrong).toBeUndefined()
    expect(standing(schedule('a', 'x', { state: 'paused', paused_why: 'It failed five times.', paused_kind: 'fault' }), false).wrong).toBe('It failed five times.')
    expect(standing(schedule('a', 'x', { last_run: failed }), false).wrong).toBe('Note 1')
  })
  it('says what to do by the kind of what went wrong, whatever its words', () => {
    const wrong = (why: Run['why'], more: Partial<Schedule> = {}) => advice(schedule('a', 'x', { last_run: run('1', { state: 'failed', why, note: 'limit server model' }), ...more }))
    expect(wrong('server').act).toBe('change')
    expect(wrong('limit').act).toBe('/providers/spending')
    expect(wrong('limit', { limit_month_usd: 5 }).act).toBe('change')
    expect(wrong('tools').act).toBe('/settings/tools')
    expect([wrong('busy').act, wrong('fault').act]).toEqual([undefined, undefined])
    expect(advice(schedule('a', 'x', { state: 'paused', paused_kind: 'rule', last_run: run('1', { why: 'busy' }) })).text).toBe('Choose its time again.')
  })
  it('gathers three or more runs with nothing new, and leaves two', () => {
    const quiet = (id: string) => run(id, { state: 'quiet' })
    expect(gathered([quiet('1'), quiet('2'), run('3'), quiet('4'), quiet('5'), quiet('6')]).map((g) => (Array.isArray(g) ? g.length : g.id))).toEqual(['1', '2', '3', 3])
  })
})
