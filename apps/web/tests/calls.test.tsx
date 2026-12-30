/* A call in this window: its microphone and loudspeaker, and what is said when one of them is not there. */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { useToasts } from '@/data/toasts'
import { chooseDevice } from '@/data/voice'
import { ViewsOver } from '@/desktop/views'
import { CallLayer, startCall, type Call } from '@/features/messages/calls'
import { MediaController } from '@/features/messages/tgcalls/lib/calls/p2p/mediaController'
import { TooltipProvider } from '@/ui'
import { FakeCore, FakeSocket, settle } from './fake-core'

const call = (more: Partial<Call> = {}): Call => ({ account: 'a', id: 'c1', chat: 'x', name: 'Charles', state: 'connected', incoming: false, video: false, at: 0, connected_at: Date.now(), muted: false, camera: false, their_camera: 'off', problem: null, why: null, ...more })
const refused = (name: string) => Promise.reject(Object.assign(new Error('Permission denied'), { name }))

/** A microphone made up for the test: how often it was asked for and with what, and its end. */
class Ear extends EventTarget { stopped = 0; stop() { this.stopped++ } }
/** The sockets made by the tests before this one: the news' own goes on through all of them. */
let before = 0
let core: FakeCore, asked: MediaStreamConstraints[], ear: Ear, ask: () => Promise<unknown>, sinks: string[], heard: ((e: { data: { pcm: ArrayBuffer } }) => void)[]
beforeEach(() => {
  core = new FakeCore(); Object.assign(FakeSocket, { OPEN: 1 }); before = FakeSocket.made.length; asked = []; ear = new Ear(); sinks = []; heard = []
  ask = async () => ({ getTracks: () => [ear], getAudioTracks: () => [ear] })
  useToasts.setState({ toasts: [] })
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: { getUserMedia: (c: MediaStreamConstraints) => { asked.push(c); return ask() } } })
  vi.stubGlobal('AudioContext', class {
    audioWorklet = { addModule: async () => {} }
    setSinkId(id: string) { sinks.push(id); return Promise.resolve() }
    createMediaStreamSource() { return { connect() {} } }
    close() { return Promise.resolve() }
    resume() { return Promise.resolve() }
  })
  vi.stubGlobal('AudioWorkletNode', class { port = { set onmessage(f: (typeof heard)[number]) { heard.push(f) } } })
  core.reply('GET', /^\/linked\/calls$/, () => [])
  core.reply('POST', /\/call$/, () => call())
  core.reply('PUT', /\/mute$/, (body) => call(body as Partial<Call>))
})
afterEach(async () => { act(() => FakeSocket.made.forEach((s) => s.tells('linked.call', 'a', { ...call({ state: 'ended' }) }))); await settle(); chooseDevice('microphone', null); chooseDevice('speaker', null); vi.unstubAllGlobals() })

const begin = async () => {
  render(<TooltipProvider><ViewsOver /><CallLayer /></TooltipProvider>)
  await settle()
  await act(async () => { await startCall('a', 'x') }); await settle()
}
const voice = () => FakeSocket.made.slice(before).filter((s) => s.url.endsWith('/calls/c1/voice'))
const toasts = () => useToasts.getState().toasts.filter((t) => !t.leaving).map((t) => t.text)
const muted = () => core.asked.filter((a) => a.method === 'PUT' && a.path.endsWith('/mute')).map((a) => a.body)

describe('a call', () => {
  it('uses the microphone and the loudspeaker the person chose', async () => {
    chooseDevice('microphone', { id: 'headset', label: 'Headset' }); chooseDevice('speaker', { id: 'desk', label: 'Desk' })
    await begin()
    expect(asked).toHaveLength(1)
    expect((asked[0].audio as MediaTrackConstraints).deviceId).toEqual({ ideal: 'headset' })
    expect(sinks).toEqual(['desk'])
    expect(screen.queryByText(/cannot hear you/)).toBeNull()
  })

  it('says that nobody hears the person while their microphone is off, and asks for it again', async () => {
    ask = () => refused('NotAllowedError')
    await begin()
    // They are heard all the same.
    expect(voice()).toHaveLength(1)
    expect(toasts()).toEqual(['The microphone could not be opened, so Charles cannot hear you. It is blocked for Demido. Allow it in the settings of your browser or system.'])
    expect(screen.getByText('Charles cannot hear you: your microphone is off')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Mute' })).toBeNull()
    // Allowed now: the same button opens it, and the call was never muted.
    ask = async () => ({ getTracks: () => [ear], getAudioTracks: () => [ear] })
    fireEvent.click(screen.getByRole('button', { name: 'Turn on the microphone' })); await settle()
    expect(screen.queryByText(/cannot hear you/)).toBeNull()
    expect(screen.getByRole('button', { name: 'Mute' })).toBeTruthy()
    expect(toasts()).toEqual([])
    expect(muted()).toEqual([])
    expect(voice()).toHaveLength(1)
    expect(asked).toHaveLength(2)
  })

  it('says so when the microphone goes away in the middle, and sends nothing while it is muted', async () => {
    await begin()
    const socket = voice()[0] as FakeSocket & { send: (d: ArrayBuffer) => void }
    const sent: ArrayBuffer[] = []
    socket.send = (d) => sent.push(d); socket.opens()
    const pcm = new ArrayBuffer(4)
    heard[0]({ data: { pcm } }); expect(sent).toHaveLength(1)
    fireEvent.click(screen.getByRole('button', { name: 'Mute' })); await settle()
    heard[0]({ data: { pcm } }); expect(sent).toHaveLength(1)
    expect(muted()).toEqual([{ muted: true }])
    act(() => void ear.dispatchEvent(new Event('ended'))); await settle()
    expect(toasts()).toEqual(['The microphone went away. Charles cannot hear you.'])
    // Turned on again: heard again, though it was muted before.
    fireEvent.click(screen.getByRole('button', { name: 'Turn on the microphone' })); await settle()
    expect(muted()).toEqual([{ muted: true }, { muted: false }])
    heard[1]({ data: { pcm } }); expect(sent).toHaveLength(2)
  })

  it('lets the microphone go when it ends, also while the browser still asks', async () => {
    let give: (s: unknown) => void = () => {}
    ask = () => new Promise((r) => { give = r })
    await begin()
    act(() => FakeSocket.made.forEach((s) => s.tells('linked.call', 'a', { ...call({ state: 'ended' }) }))); await settle()
    await act(async () => give({ getTracks: () => [ear] })); await settle()
    expect(ear.stopped).toBe(1)
    expect(toasts()).toEqual([])
  })
})

describe('a call another window has', () => {
  const told = (more: Partial<Call>) => act(() => FakeSocket.made.forEach((s) => s.tells('linked.call', 'a', { ...call(more) })))
  it('is taken here when the person asks, and given up when another takes it', async () => {
    render(<TooltipProvider><ViewsOver /><CallLayer /></TooltipProvider>); await settle()
    told({ window: true }); await settle()
    expect(screen.getByRole('dialog', { name: 'Call with Charles' }).textContent).toContain('in another window')
    expect(voice()).toHaveLength(0)
    told({ window: false }); await settle()
    expect(screen.getByRole('dialog', { name: 'Call with Charles' }).textContent).toContain('its window was closed')
    fireEvent.click(screen.getByRole('button', { name: 'Continue here' })); await settle()
    expect(voice()).toHaveLength(1)
    expect(asked).toHaveLength(1)
    expect(JSON.parse(sessionStorage.getItem('demido.calls')!)).toEqual(['a/c1'])
    // Another window took it: this one's microphone is let go, and it does not take it back.
    act(() => voice()[0].onmessage?.({ data: '{"type":"taken"}' })); await settle()
    expect(ear.stopped).toBe(1)
    act(() => voice()[0].breaks()); await settle(1100)
    expect(voice()).toHaveLength(1)
    expect(screen.getByRole('button', { name: 'Continue here' })).toBeTruthy()
    expect(JSON.parse(sessionStorage.getItem('demido.calls')!)).toEqual([])
  })

  it('goes on after its connection breaks, and asks before the page is closed', async () => {
    await begin()
    const leaves = () => { const e = new Event('beforeunload', { cancelable: true }); window.dispatchEvent(e); return !e.defaultPrevented }
    expect(leaves()).toBe(false)
    act(() => voice()[0].breaks()); await settle(1100)
    expect(voice()).toHaveLength(2)
    expect(asked).toHaveLength(1)
    told({ state: 'ended' }); await settle()
    expect(leaves()).toBe(true)
  })

  it('goes on by itself after the page is loaded again', async () => {
    core.reply('GET', /^\/linked\/calls$/, () => [call({ muted: true }), call({ id: 'c2', service: 'telegram', name: 'Dora' })])
    core.reply('POST', /\/hangup$/, () => ({}))
    sessionStorage.setItem('demido.calls', '["a/c1","a/c2"]')
    vi.resetModules()
    const again = await import('@/features/messages/calls')
    const { useToasts: newToasts } = await import('@/data/toasts')
    const ui = await import('@/ui')
    render(<ui.TooltipProvider><again.CallLayer /></ui.TooltipProvider>); await settle()
    expect(voice()).toHaveLength(1)
    // A Telegram call's key was in the page: it is hung up, and that is said.
    expect(core.asked.filter((a) => a.path.endsWith('/hangup')).map((a) => a.path)).toEqual(['/linked/a/calls/c2/hangup'])
    expect(newToasts.getState().toasts.map((t) => t.text)).toEqual(['The call with Dora ended, because this page was loaded again.'])
  })
})

describe('a Telegram call\'s microphone', () => {
  const media = () => new MediaController({ addTransceiver: () => ({ sender: { replaceTrack: async () => {}, getParameters: () => ({ encodings: [] }), setParameters: async () => {} }, mid: '0' }) } as never, () => {}, () => {})
  it('is the one the person chose, and why there is none is kept until there is one', async () => {
    chooseDevice('microphone', { id: 'headset', label: 'Headset' })
    ask = () => refused('NotFoundError')
    const m = media()
    await m.startAudio()
    expect((asked[0].audio as MediaTrackConstraints).deviceId).toEqual({ ideal: 'headset' })
    expect(m.noMicrophone).toBe('There is none on this computer. Connect one, and it is found by itself.')
    ask = async () => ({ getTracks: () => [ear], getAudioTracks: () => [ear] })
    expect(await m.setMuted(false)).toBe(true)
    expect(m.noMicrophone).toBeUndefined()
    ear.dispatchEvent(new Event('ended'))
    expect(m.noMicrophone).toBe('It went away.')
    m.destroy()
  })
})
