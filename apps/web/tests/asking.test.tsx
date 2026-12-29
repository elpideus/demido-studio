/* Asking Demido from the desktop: the words are the same in every place, leave the box as they are sent, and are never
   lost when they cannot be. */
import { beforeAll, beforeEach, describe, expect, it } from 'vitest'
import { fireEvent, render, screen } from '@testing-library/react'
import { look } from '@/data/core'
import { ask, ASKED, newTalk, useTalk } from '@/data/desk'
import { draftOf, setDraft } from '@/data/drafts'
import { startSessions, useReal } from '@/data/real-sessions'
import { useToasts } from '@/data/toasts'
import { AskBox, Talk } from '@/desktop/demido'
import { TooltipProvider } from '@/ui'
import { FakeCore, LATER, Refusal, settle } from './fake-core'

let core: FakeCore
let answering = false
const queued: object[] = []
const session = { id: 's', title: 'A talk', model: 'small', thinking: 'off', created_at: 1, updated_at: 1, messages: 0 }
const said = (id: string, role: string, content: string, state = 'done') => ({ id, session_id: 's', seq: 1, role, content, thought: null, state, problem: null, model: null, timings: null, steps: [], created_at: 1 })
const words = () => draftOf(ASKED, '')
const boxes = () => screen.getAllByRole<HTMLTextAreaElement>('textbox', { name: 'Ask Demido' })

beforeAll(() => { core = new FakeCore(); core.reply('GET', /^\/sessions$/, () => []); return look().then(() => startSessions()) })
beforeEach(() => {
  core = new FakeCore()
  answering = false
  queued.length = 0
  setDraft(ASKED, '', '')
  newTalk()
  useTalk.setState({ open: false, sending: false })
  useReal.setState({ list: [], open: {} })
  useToasts.setState({ toasts: [] })
  core.reply('GET', /^\/sessions$/, () => [session])
  core.reply('GET', /^\/sessions\/s$/, () => ({ session, messages: answering ? [said('m1', 'user', 'First'), said('m2', 'assistant', '', 'answering')] : [], instructions: '', answering, thinking_choices: null, summaries: [], context: { used: 1, limit: 1000, compact_at: 900, auto: true }, tasks: [], queued: [...queued], changes: [] }))
  core.reply('POST', /^\/sessions$/, () => session)
})

describe('asking Demido', () => {
  it('has the same words in every place, and sends them once', async () => {
    core.reply('POST', /^\/sessions\/s\/messages$/, () => LATER)
    render(<TooltipProvider><AskBox place="panel" /><AskBox place="home" /></TooltipProvider>)
    fireEvent.change(boxes()[0], { target: { value: 'What is on today?' } })
    expect(boxes()[1].value).toBe('What is on today?')
    fireEvent.keyDown(boxes()[1], { key: 'Enter' })
    fireEvent.keyDown(boxes()[0], { key: 'Enter' })
    await settle(20)
    expect(boxes().map((b) => b.value)).toEqual(['', ''])
    expect(core.all('POST', /\/messages$/).map((a) => a.body)).toEqual([expect.objectContaining({ content: 'What is on today?' })])
  })

  it('does not send the Enter that ends a word being composed', async () => {
    render(<TooltipProvider><AskBox place="panel" /></TooltipProvider>)
    fireEvent.change(boxes()[0], { target: { value: '日本' } })
    fireEvent.keyDown(boxes()[0], { key: 'Enter', isComposing: true })
    await settle(5)
    expect(core.all('POST', /./)).toEqual([])
    expect(boxes()[0].value).toBe('日本')
  })

  it('gives the words back when they were not sent, before what was typed since', async () => {
    core.reply('POST', /^\/sessions\/s\/messages$/, () => LATER)
    setDraft(ASKED, '', 'One')
    const sent = ask()
    await settle(20)
    setDraft(ASKED, '', 'Two')
    await core.last('POST', /\/messages$/).answer({ error: { code: 'busy', message: 'One moment.' } }, 503)
    await sent
    expect(words()).toBe('One\n\nTwo')
  })

  it('gives them back when no session could be started, from the launcher too', async () => {
    core.reply('POST', /^\/sessions$/, () => new Refusal(500, 'broken', 'The disk is full.'))
    await ask('From the launcher')
    expect(words()).toBe('From the launcher')
    expect(useTalk.getState()).toMatchObject({ session: null, sending: false })
  })

  it('puts what the launcher asks in the box while something else is being sent', async () => {
    core.reply('POST', /^\/sessions\/s\/messages$/, () => LATER)
    const first = ask('First')
    await settle(20)
    await ask('Second')
    expect(words()).toBe('Second')
    await core.last('POST', /\/messages$/).answer({ said: said('m1', 'user', 'First'), answer: said('m2', 'assistant', '', 'answering') })
    await first
    expect(words()).toBe('Second')
  })

  it('waits for the end of an answer that is being written, and says so', async () => {
    answering = true
    useTalk.setState({ session: 's', open: true })
    useReal.setState({ list: [session as never] })
    core.reply('POST', /^\/sessions\/s\/queued$/, (body) => { const q = { id: 'q', session_id: 's', plan: false, pictures: [], now: false, held: false, created_at: 1, ...(body as object) }; queued.push(q); return q })
    render(<TooltipProvider><Talk /></TooltipProvider>)
    await settle(5)
    await ask('And tomorrow?')
    await settle(5)
    expect(core.all('POST', /\/messages$/)).toEqual([])
    expect(screen.getByText('And tomorrow?').textContent).toContain('After this answer')
  })
})
