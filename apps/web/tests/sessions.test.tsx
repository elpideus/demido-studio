/* The sessions' screen: each box has its own session's words, each answer lands in its own session, and an error or a
   lost connection takes nothing off the screen. */
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useNavigate, type NavigateFunction } from 'react-router'
import { readApps } from '@/data/apps'
import { look } from '@/data/core'
import { draftNames, draftOf, dropDraft } from '@/data/drafts'
import { startSessions, useReal, type CoreMessage, type SessionDetail } from '@/data/real-sessions'
import { useSettings } from '@/data/settings'
import { useToasts } from '@/data/toasts'
import { useDesk } from '@/desktop/store'
import { Sessions } from '@/features/sessions'
import { BREAKS, FakeCore, LATER, Refusal, settle } from './fake-core'

/** The words of each message that is drawn, each time it is. */
const drawn = vi.hoisted(() => [] as string[])
vi.mock('@/ui/prose', async (real) => {
  const { createElement } = await import('react')
  const its = await real<typeof import('@/ui/prose')>()
  return { ...its, Prose: (p: Parameters<typeof its.Prose>[0]) => { drawn.push(p.text); return createElement(its.Prose, p) } }
})

let core: FakeCore
let go: NavigateFunction
const message = (id: string, role: 'user' | 'assistant', content: string, more: Partial<CoreMessage> = {}): CoreMessage => ({ id, session_id: '', seq: 1, role, content, thought: null, state: 'done', problem: null, model: null, timings: null, steps: [], created_at: 1, ...more })
const session = (id: string) => ({ id, title: `Session ${id}`, model: 'small', thinking: 'off', created_at: 1, updated_at: 1, messages: 1 })
const said: Record<string, CoreMessage[]> = {}
let answering: Record<string, boolean> = {}
const detail = (id: string): SessionDetail => ({ session: session(id), messages: said[id] ?? [], instructions: '', answering: answering[id] ?? false, thinking_choices: null, summaries: [], context: { used: 1, limit: 1000, compact_at: 900, auto: true }, tasks: [], queued: [], changes: [] }) as SessionDetail

function Way() { go = useNavigate(); return null }
const show = (at: string) => render(<MemoryRouter initialEntries={[at]}><Way /><Routes><Route path="/sessions/*" element={<Sessions />} /></Routes></MemoryRouter>)
const box = () => screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Message' })
const type = (text: string) => fireEvent.change(box(), { target: { value: text } })
const enter = (more: object = {}) => fireEvent.keyDown(box(), { key: 'Enter', ...more })
const to = async (path: string) => { await act(async () => { await go(path) }); await settle() }

beforeAll(() => { core = new FakeCore(); return look().then(() => startSessions()) })
beforeEach(async () => {
  core = new FakeCore()
  for (const name of draftNames('')) dropDraft(name)
  answering = {}
  for (const id of ['a', 'b']) said[id] = [message(`${id}1`, 'user', `Asked in ${id}`), message(`${id}2`, 'assistant', `Answered in ${id}`)]
  core.reply('GET', /^\/sessions$/, () => [session('a'), session('b')])
  core.reply('GET', /^\/sessions\/groups$/, () => [])
  core.reply('GET', /^\/sessions\/naming$/, () => ({ running: false, done: 0, of: 0 }))
  core.reply('GET', /^\/sessions\/[ab]$/, (_, path) => detail(path.split('/')[2]))
  useReal.setState({ list: [session('a'), session('b')], open: {}, unread: {}, writing: {}, working: {} })
  useToasts.setState({ toasts: [] })
})
const news = () => core.news

describe('the box of a session', () => {
  it('has its own words, whatever session is open in between', async () => {
    show('/sessions/a'); await settle()
    type('half a question')
    await to('/sessions/b')
    expect(box().value).toBe('')
    type('for b')
    await to('/sessions/a')
    expect(box().value).toBe('half a question')
  })

  it('sends once when Enter is pressed twice', async () => {
    core.reply('POST', /messages$/, () => LATER)
    show('/sessions/a'); await settle()
    type('once'); enter(); enter()
    await settle()
    expect(core.all('POST', /^\/sessions\/a\/messages$/)).toHaveLength(1)
  })

  it('does not send with the Enter that ends a word being composed', async () => {
    show('/sessions/a'); await settle()
    type('こんにちは')
    enter({ isComposing: true }); enter({ keyCode: 229 })
    await settle()
    expect(core.all('POST', /messages$/)).toHaveLength(0)
    expect(box().value).toBe('こんにちは')
  })

  it('gets back what was not sent, in the session it was written in', async () => {
    core.reply('POST', /messages$/, () => LATER)
    show('/sessions/a'); await settle()
    type('lost?'); enter(); await settle()
    await to('/sessions/b')
    await core.last('POST', /^\/sessions\/a\/messages$/).breaks()
    expect(box().value).toBe('')
    expect(useToasts.getState().toasts.some((t) => t.text.startsWith('Not sent.'))).toBe(true)
    await to('/sessions/a')
    expect(box().value).toBe('lost?')
    expect(draftOf('session/b', null)).toBeNull()
  })
})

describe('what a session shows', () => {
  it('is its own, when answers come in the wrong order', async () => {
    core.reply('GET', /^\/sessions\/[ab]$/, () => LATER)
    show('/sessions/a'); await settle()
    const first = core.last('GET', /^\/sessions\/a$/)
    await to('/sessions/b')
    await core.last('GET', /^\/sessions\/b$/).answer(detail('b'))
    await first.answer(detail('a'))
    expect(screen.getByText('Answered in b')).toBeTruthy()
    expect(screen.queryByText('Answered in a')).toBeNull()
  })

  it('puts right what an answer cost when its provider says it, without reading the session again', async () => {
    const used = { reused: 0, read: 100, written: 12, per_second: 0, took_ms: 900, cost_usd: 0.05, cost_exact: false }
    said.a = [message('a1', 'user', 'Asked in a'), message('a2', 'assistant', 'Half an', { state: 'stopped', model: 'openrouter/some/model', timings: used })]
    show('/sessions/a'); await settle()
    expect(screen.getByText('12 t · $0.0500')).toBeTruthy()
    const read = core.all('GET', /^\/sessions\/a$/).length
    act(() => news().tells('message.cost', 'a', { message: 'a2', cost_usd: 0.02, cost_exact: true }))
    expect(screen.getByText('12 t · $0.0200')).toBeTruthy()
    expect(core.all('GET', /^\/sessions\/a$/)).toHaveLength(read)
  })

  it('says what an answer cost that ended before it wrote anything', async () => {
    const used = { reused: 0, read: 1540, written: 0, per_second: 0, took_ms: 900, cost_usd: 0.03, cost_exact: false }
    said.a = [message('a1', 'user', 'Asked in a'), message('a2', 'assistant', '', { state: 'failed', problem: 'OpenCode ended without answering.', model: 'opencode/some/model', timings: used })]
    show('/sessions/a'); await settle()
    expect(screen.getByText('$0.0300')).toBeTruthy()
  })

  it('stays when it could not be read again, and says so', async () => {
    show('/sessions/a'); await settle()
    core.reply('GET', /^\/sessions\/a$/, () => BREAKS)
    act(() => news().tells('message.added', 'a', { message: 'a3' }))
    await settle(20)
    expect(screen.getByText('Answered in a')).toBeTruthy()
    core.reply('GET', /^\/sessions\/a$/, () => detail('a'))
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    await settle(20)
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
  })

  it('goes when the core says that it was deleted', async () => {
    show('/sessions/a'); await settle()
    core.reply('GET', /^\/sessions\/a$/, () => new Refusal(404, 'not_found', 'There is no such session.'))
    act(() => news().tells('message.added', 'a', { message: 'a3' }))
    await settle(20)
    expect(screen.queryByText('Answered in a')).toBeNull()
  })

  it('draws only the message being written, for each piece of it', async () => {
    said.a = [...said.a, message('a3', 'user', 'More?'), message('a4', 'assistant', '', { state: 'answering' })]
    answering = { a: true }
    show('/sessions/a'); await settle()
    drawn.length = 0
    for (const text of ['One', ' two', ' three']) { act(() => news().tells('message.delta', 'a', { message: 'a4', text, thought: '' })); await settle(60) }
    expect(screen.getByText('One two three')).toBeTruthy()
    expect(drawn.at(-1)).toBe('One two three')
    expect(drawn).not.toContain('Answered in a')
    // Nor is what did not change drawn again when the session is read again.
    drawn.length = 0
    act(() => news().tells('session.message', 'a')); await settle(20)
    expect(drawn).not.toContain('Answered in a')
  })
})

describe('a step that changed something outside the folder', () => {
  it('is undone from its own line, in any session, and stays in view among many', async () => {
    const looked = { tool: 'read_app', args: { app: 'Counter' }, state: 'done', result: 'x', took_ms: 5 }
    const changed = { tool: 'change_app', args: { app: 'Counter' }, state: 'done', result: 'Changed.', took_ms: 5, undo: { app: 'counter', version: 2, before: 1 } }
    const steps = [looked, looked, looked, changed] as { undone_at?: number }[]
    said.a = [message('a1', 'user', 'A reset button, please'), message('a2', 'assistant', 'Done.', { session_id: 'a', steps: steps as never })]
    core.reply('POST', /made\/3\/undo$/, () => { said.a = [said.a[0]!, { ...said.a[1]!, steps: [...steps.slice(0, 3), { ...changed, undone_at: 9 }] as never }]; return [{ n: 3, kind: 'app', said: 'Changed the app Counter', can_undo: false, undone: true }] })
    show('/sessions/a'); await settle(20)
    expect(screen.getByText('Changed the app')).toBeTruthy()
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Undo' })) }); await settle(20)
    expect(core.last('POST', /undo$/).path).toBe('/sessions/a/messages/a2/made/3/undo')
    expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull()
    expect(screen.getByText('Undone')).toBeTruthy()
  })
})

describe('a step that made an app', () => {
  it('says so once, and opens it where it is still there', async () => {
    const step = (name: string) => ({ tool: 'make_app', args: { name, app_name: name }, state: 'done', result: `Made the app "${name}" (version 1): it is in the dock.`, took_ms: 5 })
    said.a = [message('a1', 'user', 'A counter, please'), message('a2', 'assistant', 'It is ready.', { steps: [step('Counter'), step('Gone')] as never })]
    core.reply('GET', /^\/apps$/, () => [{ id: 'counter-2', name: 'Counts', own_name: 'Counter', icon: 'leaf', version: 1, versions: 1, needs: [], granted: [], added_at: 2 }, { id: 'counter', name: 'Counter', icon: 'leaf', version: 1, versions: 1, needs: [], granted: [], added_at: 1 }])
    useSettings.setState((s) => ({ core: { ...s.core, 'appearance.desktop': { key: 'appearance.desktop', value: true } as never } }))
    await readApps()
    show('/sessions/a'); await settle(20)
    const line = screen.getAllByText('Made the app')[0]!.closest('summary')!
    expect(line.textContent, 'what was made is said once').toBe('Made the app Counter')
    // The newest of that name, by the name the person gave it; and nothing to press for one that was deleted.
    expect(screen.getAllByRole('button', { name: /^Open Count/ }).map((b) => b.getAttribute('aria-label'))).toEqual(['Open Counts'])
    act(() => { fireEvent.click(screen.getByRole('button', { name: 'Open Counts' })) })
    expect(useDesk.getState().wins.map((w) => w.path)).toContain('/apps/counter-2')
  })
})
