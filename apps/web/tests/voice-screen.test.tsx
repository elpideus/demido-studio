/* Voice: what it needs and how to get it, where the words of a talk go, the voices, and the talk itself. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router'
import { useCharacters } from '@/data/characters'
import { useLocal } from '@/data/local-models'
import { useOwnServers } from '@/data/own-servers'
import { useProviders } from '@/data/providers'
import { useReal } from '@/data/real-sessions'
import { setting, useSettings } from '@/data/settings'
import { chooseDevice, useDevices, type Snapshot, type VoicePart, type VoiceStatus } from '@/data/voice'
import { useToasts } from '@/data/toasts'
import { feature } from '@/features/voice'
import { called } from '@/data/model-names'
import { wordsGo } from '@/features/voice/where'
import { TooltipProvider } from '@/ui'
import { FakeCore, Refusal, settle } from './fake-core'

/** A talk without a microphone: the test says what happens in it. */
const talks = vi.hoisted(() => [] as { opts: Record<string, unknown>; closed: number; tells: (s: object) => void }[])
vi.mock('@/data/voice', async (real) => ({
  ...(await real<object>()),
  Conversation: class {
    closed = 0; userLevel = 0; modelLevel = 0
    private listeners = new Set<() => void>()
    private snap = { phase: 'starting', lines: [], problem: null, model: null, session: null, muted: false } as Snapshot
    constructor(readonly opts: Record<string, unknown>) { talks.push(this) }
    subscribe = (l: () => void) => { this.listeners.add(l); return () => { this.listeners.delete(l) } }
    getSnapshot = () => this.snap
    tells(s: object) { this.snap = { ...this.snap, ...s }; this.listeners.forEach((l) => l()) }
    async start() {}
    close() { this.closed++; this.tells({ phase: 'closed' }) }
    answerNow() {} stopSpeaking() {} tick() {}
    setMuted(muted: boolean) { this.tells({ muted }) }
  },
}))

const SONNET = 'anthropic/claude-sonnet-5-6'
const anthropic = { id: 'anthropic', name: 'Anthropic', accounts: [], chosen: [{ id: SONNET, provider: 'anthropic', name: 'Claude Sonnet 5.6', thinking: [], chosen: true }] }
const part = (id: VoicePart['id'], more: Partial<VoicePart> = {}): VoicePart => ({ id, bytes: 200_000_000, here: 200_000_000, state: 'here', needed: id !== 'whisper', problem: null, ...more })
const MISSING = { here: 0, state: 'missing' }
const parts = (more: Partial<VoicePart> = {}): VoicePart[] => [...(['hearing', 'speaking', 'voices'] as const).map((id) => part(id, more)), part('whisper', { bytes: 1_000_000_000, ...MISSING })]
const status = (more: Partial<VoiceStatus> = {}): VoiceStatus => ({ ready: true, missing_bytes: 0, whisper: false, whisper_bytes: 1_000_000_000, voices: [{ id: '2181', present: true }, { id: '9', present: true }], parts: parts(), downloading: null, problem: null, folder: '/home/x/voice', ...more })

let core: FakeCore, now: VoiceStatus
beforeEach(() => {
  core = new FakeCore(); talks.length = 0; now = status()
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(1400)
  useSettings.setState({ own: {} })
  useLocal.setState({ list: { models: [{ id: 'small', state: 'loaded' }] } as never, error: null })
  useProviders.setState({ providers: [anthropic] as never })
  useOwnServers.setState({ servers: [] })
  useCharacters.setState({ list: null, error: null })
  useReal.setState({ list: [] })
  core.reply('GET', /^\/voice$/, () => now)
  core.reply('GET', /^\/characters$/, () => [])
})
const own = (values: Record<string, unknown>) => act(() => useSettings.setState({ own: values }))

let at = ''
function Where() { const l = useLocation(); at = l.pathname + l.search; return null }
async function show(path = '/voice') {
  render(<TooltipProvider><MemoryRouter initialEntries={[path]}><Where /><Routes><Route path="/voice/*" element={<feature.Page />} /><Route path="*" element={null} /></Routes></MemoryRouter></TooltipProvider>)
  await settle(20)
}
const press = async (name: string | RegExp) => { fireEvent.click(screen.getAllByRole('button', { name })[0]!); await settle(20) }
const start = () => document.querySelector<HTMLElement>('.voice-start')!

describe('where the words of a talk go', () => {
  it('stays home only when it does', () => {
    expect(wordsGo(null, false)).toEqual({ out: false, text: 'A model answers on this computer, so what you say stays here.' })
    expect(wordsGo('small', true).text).toContain('what it searches for goes there')
    expect(wordsGo(SONNET, false)).toEqual({ out: true, text: 'Your words, as text and not as sound, are sent to Anthropic, where Claude Sonnet 5.6 answers.' })
    expect(wordsGo('claude-code/opus', false).out).toBe(true)
  })
  it('knows a server of the person’s own by where it is', () => {
    const server = (place: string) => useOwnServers.setState({ servers: [{ id: 's', name: 'Attic', place, models: [{ facts: { id: 'own/s/qwen', name: 'qwen', chosen: true, place } }] }] as never })
    server('here'); expect(wordsGo('own/s/qwen', false)).toMatchObject({ out: false, text: expect.stringContaining('on this computer') })
    server('home'); expect(wordsGo('own/s/qwen', false)).toMatchObject({ out: false, text: expect.stringContaining('stay on your home network') })
    server('elsewhere'); expect(wordsGo('own/s/qwen', false).out).toBe(true)
  })
  it('has a name for a model that is not among those chosen', () => {
    expect([called(SONNET), called('anthropic/claude-haiku-5-5'), called('openai/gpt-5')]).toEqual(['Claude Sonnet 5.6', 'Claude Haiku 5.5', 'GPT 5'])
  })
})

describe('the Voice screen', () => {
  it('says what leaves this computer, and to whom, for the model that is chosen', async () => {
    await show()
    expect(start().textContent).toContain('what you say stays here')
    own({ 'voice.model': SONNET })
    expect(start().textContent).toContain('are sent to Anthropic, where Claude Sonnet 5.6 answers')
    expect(start().textContent).not.toContain('stays here')
  })
  it('gets its parts, shows how far it is, and says why it failed', async () => {
    now = status({ ready: false, missing_bytes: 800_000_000, voices: [{ id: '2181', present: false }], parts: parts(MISSING) })
    core.reply('POST', /^\/voice\/download$/, () => { now = { ...now, downloading: { done: 200, total: 800, file: 'x', stage: 'downloading', stopping: false } }; return now })
    await show()
    expect(screen.queryByRole('button', { name: 'Talk' })).toBeNull()
    await press('Download')
    expect(core.last('POST', /download$/).body).toEqual({ whisper: false })
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('25')
    cleanup()
    now = { ...now, downloading: null }
    core.reply('POST', /^\/voice\/download$/, () => new Refusal(500, 'io', 'The disk is full.'))
    await show()
    await press('Download')
    expect(start().textContent).toContain('The disk is full.')
  })
  it('stops a download, and goes on from there', async () => {
    const on = { done: 200_000_000, total: 600_000_000, file: 'x', stage: 'downloading', stopping: false }
    now = status({ ready: false, missing_bytes: 400_000_000, parts: [part('hearing'), part('speaking', { here: 0, state: 'downloading' }), part('voices', { here: 0, state: 'waiting' }), part('whisper', MISSING)], downloading: on })
    core.reply('POST', /download\/stop$/, () => { now = { ...now, downloading: { ...on, stopping: true } }; return now })
    await show()
    expect(screen.getByText('It is next.')).toBeTruthy()
    await press('Stop')
    expect(screen.getAllByText('Stopping…').length).toBeGreaterThan(0)
    now = { ...now, downloading: null, parts: [part('hearing'), part('speaking', { here: 50_000_000, state: 'partly' }), part('voices', MISSING), part('whisper', MISSING)] }
    act(() => core.news.tells('voice.download_stopped', null)); await settle(20)
    expect(start().textContent).toMatch(/is still to come\. The download goes on where it stopped\./)
    expect(screen.getByRole('button', { name: 'Go on downloading' })).toBeTruthy()
  })
  it('says how each part stands, and removes one only after a yes', async () => {
    now = status({ whisper: true, parts: [...parts().slice(0, 3), part('whisper', { bytes: 1_000_000_000, here: 1_000_000_000 })] })
    core.reply('DELETE', /^\/voice\/files\/whisper$/, () => { now = status(); return now })
    await show()
    const row = () => screen.getByText('A second listener').closest<HTMLElement>('.d-setting')!
    expect(row().textContent).toMatch(/On this computer: /)
    await press('Remove a second listener')
    expect(core.all('DELETE', /./)).toHaveLength(0)
    expect(screen.getByRole('dialog').textContent).toContain('Voice goes on without it.')
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Remove' })); await settle(20)
    expect(row().textContent).toMatch(/Not on this computer: /)
    expect(within(row()).getByRole('button', { name: 'Download' })).toBeTruthy()
  })
  it('lets a voice say the person’s sentence, one at a time', async () => {
    const said: string[] = []
    vi.stubGlobal('AudioContext', class { createBufferSource() {} close() { return Promise.resolve() } })
    vi.stubGlobal('WebSocket', class { static OPEN = 1; readyState = 1; onclose = null; onmessage: ((m: { data: string }) => void) | null = null; constructor(url: string) { said.push(new URL(url).search); sockets.push(this) } send() {} close() {} })
    const sockets: { onmessage: ((m: { data: string }) => void) | null }[] = []
    await show()
    fireEvent.change(screen.getByLabelText('What it says to be heard'), { target: { value: 'Good morning, Mira.' } })
    await press('Hear Voice 1')
    expect(screen.getByRole('button', { name: 'Stop Voice 1' })).toBeTruthy()
    await press('Hear Voice 2')
    expect(said.map((q) => Object.fromEntries(new URLSearchParams(q)))).toEqual([{ say: 'Good morning, Mira.', voice: '2181' }, { say: 'Good morning, Mira.', voice: '9' }])
    expect(screen.queryByRole('button', { name: 'Stop Voice 1' })).toBeNull()
    act(() => sockets[1]!.onmessage!({ data: JSON.stringify({ type: 'error', message: 'Its files are not here.' }) })); await settle(20)
    expect(useToasts.getState().toasts.at(-1)!.text).toBe('The voice could not be heard. Its files are not here.')
    expect(screen.getByRole('button', { name: 'Hear Voice 2' })).toBeTruthy()
    vi.unstubAllGlobals()
  })
  it('leads to a model when there is none', async () => {
    useLocal.setState({ list: { models: [] } as never }); useProviders.setState({ providers: [] })
    await show()
    await press('Get a model')
    expect(at).toBe('/models')
  })
  it('offers another model when the chosen one is gone', async () => {
    own({ 'voice.model': 'old' })
    await show()
    await press('Let Demido choose')
    expect(setting('voice.model', '')).toBe('')
    expect(screen.getByRole('button', { name: 'Talk' })).toBeTruthy()
  })
  it('chooses a voice, and plays one at a time', async () => {
    const played: string[] = [], paused: string[] = []
    vi.stubGlobal('Audio', class { onended = null; constructor(readonly src: string) {} play() { played.push(this.src); return Promise.resolve() } pause() { paused.push(this.src) } })
    await show()
    fireEvent.click(screen.getByRole('radio', { name: 'Voice 2' }))
    expect(setting('voice.real', '')).toBe('9')
    await press('Hear the speaker of Voice 1'); await press('Hear the speaker of Voice 2'); await press('Stop the speaker of Voice 2')
    expect([played.length, paused.length]).toEqual([2, 2])
    expect(screen.getAllByRole('button', { name: /^Hear the speaker/ })).toHaveLength(2)
  })
  it('says how the microphone stands', async () => {
    const media = async (allowed: string, kinds: string[], more: object[] = []) => {
      cleanup()
      Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: { getUserMedia: () => {}, enumerateDevices: async () => kinds.map((kind) => ({ kind, deviceId: 'default', label: 'Desk microphone' })).concat(more as never[]) } })
      Object.defineProperty(navigator, 'permissions', { configurable: true, value: { query: async () => ({ state: allowed }) } })
      await show()
      return screen.getByText('Microphone').closest('.d-setting')!
    }
    try {
      expect((await media('granted', ['audioinput'])).textContent).toContain('Ready. It is only open while you talk or dictate. It is Desk microphone.')
      const none = await media('prompt', ['audiooutput'])
      expect(none.textContent).toContain('There is none on this computer')
      expect(within(none as HTMLElement).queryByRole('button')).toBeNull()
      expect((await media('denied', ['audioinput'])).textContent).toContain('It is blocked for Demido')
      // Another one is chosen, and is still named when it is not connected.
      await media('granted', ['audioinput'], [{ kind: 'audioinput', deviceId: 'a', label: 'Desk microphone' }, { kind: 'audioinput', deviceId: 'b', label: 'Headset' }])
      fireEvent.change(screen.getByLabelText('Which microphone'), { target: { value: 'b' } })
      expect(useDevices.getState().microphone).toEqual({ id: 'b', label: 'Headset' })
      const row = await media('granted', ['audioinput'], [{ kind: 'audioinput', deviceId: 'a', label: 'Desk microphone' }])
      expect(row.textContent).toContain('The one you chose is not connected, so the system’s is used.')
      expect(screen.getByRole('option', { name: 'Headset, not connected' })).toBeTruthy()
      chooseDevice('microphone', null)
    } finally { Reflect.deleteProperty(navigator, 'mediaDevices'); Reflect.deleteProperty(navigator, 'permissions') }
    cleanup(); await show()
    expect(screen.getByText(/only to a secure address/)).toBeTruthy()
  })
})

describe('the talk', () => {
  const ready = (more: object = {}) => act(async () => talks.at(-1)!.tells({ phase: 'listening', model: SONNET, session: 'x', ...more }))
  it('names its model and its voice, and says where the words go', async () => {
    own({ 'voice.model': SONNET, 'voice.real': '9' })
    await show('/voice/talk')
    expect(talks.at(-1)!.opts).toMatchObject({ voice: '9', bargeIn: true, model: SONNET })
    await ready()
    expect(document.querySelector('.talk__who')!.textContent).toContain('Claude Sonnet 5.6 · Voice 2')
    expect(document.querySelector('.talk')!.textContent).not.toContain('claude-sonnet-5-6')
    expect(document.querySelector('.talk__note')!.textContent).toContain('are sent to Anthropic')
  })
  it('is with a character: its name, its voice, and its own model, which no other takes the place of', async () => {
    core.reply('GET', /^\/characters$/, () => [{ id: 'm', name: 'Mira', about: '', instructions: '', model: SONNET, thinking: null, temperature: null, voice: '9', picture: null, created_at: 1, updated_at: 1 }])
    own({ 'voice.model': 'small' })
    await show('/voice/talk?character=m')
    expect(talks).toHaveLength(1)
    expect(talks[0]!.opts).toMatchObject({ character: 'm', model: undefined })
    await ready()
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('Mira')
    expect(document.querySelector('.talk__who')!.textContent).toContain('Voice 2')
    expect(document.querySelector('.talk__state')!.textContent).toBe('Mira is listening')
    expect((talks[0] as unknown as { who: string }).who).toBe('Mira')
  })
  it('does not lose a character whose model is gone', async () => {
    core.reply('GET', /^\/characters$/, () => [{ id: 'm', name: 'Mira', about: '', instructions: '', model: 'old', thinking: null, temperature: null, voice: null, picture: null, created_at: 1, updated_at: 1 }])
    await show('/voice/talk?character=m')
    expect(talks[0]!.opts).toMatchObject({ character: 'm', model: 'small' })
    // And it is said who answers instead.
    expect(document.querySelector('.talk__you')!.textContent).toMatch(/Mira’s own model, .+, is not here any more\. .+ answers in its place\./)
    await press('Choose its model')
    expect(at).toBe('/characters/m')
  })
  it('closes the microphone when the connection is lost, and goes on in the same session', async () => {
    await show('/voice/talk')
    await ready({ model: 'small' })
    await act(async () => talks[0]!.tells({ phase: 'closed' }))
    expect(talks[0]!.closed).toBe(1)
    expect(document.querySelector('.talk')!.textContent).toContain('The connection was lost')
    await press('Go on talking')
    expect(talks).toHaveLength(2)
    expect(talks[1]!.opts).toMatchObject({ session: 'x', model: undefined })
    cleanup()
    expect(talks.map((t) => t.closed)).toEqual([1, 1])
  })
  it('is not begun again by a setting changed meanwhile', async () => {
    await show('/voice/talk')
    own({ 'voice.bargeIn': false, 'voice.real': '9' }); await settle(20)
    expect(talks).toHaveLength(1)
  })
  it('turns the microphone off with M, and is left with Escape', async () => {
    await show('/voice/talk')
    await ready()
    fireEvent.keyDown(document.querySelector('.talk')!, { key: 'm' })
    expect(screen.getByRole('button', { name: 'Microphone off' })).toBeTruthy()
    fireEvent.keyDown(document.querySelector('.talk')!, { key: 'Escape' }); await settle(20)
    expect(at).toBe('/voice')
    expect(talks[0]!.closed).toBe(1)
  })
})
