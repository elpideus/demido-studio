/* A chat of a messaging service: its lines are its own, what is written to it goes to it, once, and comes back to it
   when it could not be sent. */
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { MessageCircle } from 'lucide-react'
import { look, onCoreEvent } from '@/data/core'
import { draftNames, dropDraft } from '@/data/drafts'
import { useToasts } from '@/data/toasts'
import { changeWaiting, useWaiting } from '@/features/messages/box'
import { Chats, type Chat, type Line } from '@/features/messages/conversation'
import { useUnsent } from '@/features/messages/outbox'
import type { LinkedAccount } from '@/features/messages/linked'
import { FrontContext } from '@/ui'
import { FakeCore, LATER, Refusal, settle } from './fake-core'

let core: FakeCore
const account = { id: 'acc', service: 'whatsapp', name: 'Me', handle: '+1', state: 'linked', step: null, running: true, problem: null, send_read: true, created_at: 1 } as LinkedAccount
const chat = (id: string, unread = 0): Chat => ({ account: 'acc', id, name: `Chat ${id}`, kind: 'direct', place: null, last_at: 1, last_text: '', unread, pinned: false, archived: false, muted_until: 0, about: null, members: null, marked: false, extra: null })
const line = (chatId: string, id: string, text: string, at = 1): Line => ({ chat: chatId, id, from_id: 'x', from_name: 'X', mine: false, text, at, media: null, file: false, quote: null, reactions: [], edited: false, deleted: false, forwarded: false, state: null, extra: null, starred: false, pinned: false })
const lines: Record<string, Line[]> = {}
const path = (what: string) => new RegExp(`^/linked/acc/chats/${what}`)

const show = () => render(<MemoryRouter><Chats account={account} svc={{ id: 'whatsapp', name: 'WhatsApp', icon: MessageCircle } as never} onRemove={() => {}} /></MemoryRouter>)
const open = async (name: string) => { fireEvent.click(screen.getAllByText(name)[0]); await settle(5) }
const box = () => document.querySelector<HTMLTextAreaElement>('textarea.d-composer__input')!
const type = (text: string) => fireEvent.change(box(), { target: { value: text } })
const enter = (more: object = {}) => fireEvent.keyDown(box(), { key: 'Enter', ...more })
const sends = (id: string) => core.all('POST', path(`${id}/send$`))

beforeAll(async () => { core = new FakeCore(); onCoreEvent('nothing', () => {}); await look(); await settle() })
beforeEach(() => {
  core = new FakeCore()
  for (const name of draftNames('')) dropDraft(name)
  useWaiting.setState({}, true)
  useToasts.setState({ toasts: [] })
  useUnsent.setState({}, true)
  for (const id of ['a', 'b']) lines[id] = [line(id, `${id}1`, `Said in ${id}`)]
  core.reply('GET', /^\/linked\/acc\//, () => [])
  core.reply('GET', /^\/linked\/acc\/chats$/, () => [chat('a'), chat('b')])
  core.reply('GET', path('[ab]/messages'), (_, p) => lines[p.split('/')[4]])
  core.reply('GET', /presence/, () => null)
  core.reply('POST', path('[ab]/(read|typing)'), () => true)
})

describe('a chat', () => {
  it('shows its own messages when answers come in the wrong order', async () => {
    core.reply('GET', path('a/messages'), () => LATER)
    show(); await settle(5)
    await open('Chat a')
    const late = core.all('GET', path('a/messages'))
    await open('Chat b')
    expect(screen.getByText('Said in b')).toBeTruthy()
    for (const l of late) await l.answer(lines.a)
    expect(screen.getByText('Said in b')).toBeTruthy()
    expect(screen.queryByText('Said in a')).toBeNull()
  })

  it('keeps its messages when they cannot be read again, and offers to try', async () => {
    show(); await settle(5)
    await open('Chat a')
    core.reply('GET', path('a/messages'), () => new Refusal(502, 'upstream', 'The service did not answer.'))
    act(() => core.news.tells('linked.message', 'acc', { chat: 'a', id: 'a2' }))
    await settle(80)
    expect(screen.getByText('Said in a')).toBeTruthy()
    lines.a = [...lines.a, line('a', 'a2', 'Newer', 2)]
    core.reply('GET', path('a/messages'), () => lines.a)
    fireEvent.click(screen.getByRole('button', { name: 'Try again' })); await settle(5)
    expect(screen.getByText('Newer')).toBeTruthy()
  })
})

describe('a message that comes', () => {
  const reads = () => core.all('POST', path('a/read')).length
  const comes = async () => { act(() => core.news.tells('linked.message', 'acc', { chat: 'a', id: 'a2' })); await settle(5) }
  const shown = (front: boolean) => <MemoryRouter><FrontContext.Provider value={front}><Chats account={account} svc={{ id: 'whatsapp', name: 'WhatsApp', icon: MessageCircle } as never} onRemove={() => {}} /></FrontContext.Provider></MemoryRouter>

  it('is read at once in the window in front', async () => {
    render(shown(true)); await settle(5)
    await open('Chat a')
    const before = reads()
    await comes()
    expect(reads()).toBe(before + 1)
  })

  it('stays unread in a window behind or put away, until that is in front again', async () => {
    const { rerender } = render(shown(true)); await settle(5)
    await open('Chat a')
    const before = reads()
    rerender(shown(false))
    await comes()
    expect(reads()).toBe(before)
    rerender(shown(true)); await settle(5)
    expect(reads()).toBe(before + 1)
  })

  it('stays unread while the person is in another program', async () => {
    render(shown(true)); await settle(5)
    await open('Chat a')
    const before = reads()
    const has = document.hasFocus
    try {
      document.hasFocus = () => false
      act(() => { window.dispatchEvent(new Event('blur')) })
      await comes()
      expect(reads()).toBe(before)
    } finally { document.hasFocus = has }
    act(() => { window.dispatchEvent(new Event('focus')) }); await settle(5)
    expect(reads()).toBe(before + 1)
  })
})

describe('writing to a chat', () => {
  it('sends once when Enter is pressed twice, and what is typed next after it', async () => {
    core.reply('POST', path('a/send$'), () => LATER)
    show(); await settle(5)
    await open('Chat a')
    type('first'); enter(); enter(); await settle()
    expect(sends('a')).toHaveLength(1)
    type('second'); enter(); await settle()
    expect(sends('a')).toHaveLength(1)
    await sends('a')[0].answer({ id: 'sent1' })
    expect(sends('a').map((s) => (s.body as { text: string }).text)).toEqual(['first', 'second'])
    await sends('a')[1].answer({ id: 'sent2' })
  })

  it('does not send while a word is being composed', async () => {
    show(); await settle(5)
    await open('Chat a')
    type('こんにちは'); enter({ isComposing: true }); await settle()
    expect(sends('a')).toHaveLength(0)
  })

  it('keeps what was not sent, in its chat and in order', async () => {
    core.reply('POST', path('a/send$'), () => LATER)
    show(); await settle(5)
    await open('Chat a')
    type('one'); enter(); type('two'); enter(); type('three'); await settle()
    await open('Chat b')
    await sends('a')[0].breaks()
    expect(box().value).toBe('')
    expect(sends('b')).toHaveLength(0)
    expect(document.querySelectorAll('.uns')).toHaveLength(0)
    await open('Chat a')
    expect([...document.querySelectorAll('.uns .wa__text')].map((x) => x.textContent)).toEqual(['one', 'two'])
    expect(box().value).toBe('three')
  })

  it('never sends a file that waits in another chat', async () => {
    core.reply('POST', path('b/send$'), () => ({ id: 'x' }))
    show(); await settle(5)
    await open('Chat a')
    act(() => changeWaiting('chat/acc/a/', () => [{ file: new File(['x'], 'mine.pdf'), kind: 'document' }]))
    expect(screen.getByText('mine.pdf')).toBeTruthy()
    await open('Chat b')
    expect(screen.queryByText('mine.pdf')).toBeNull()
    type('hello'); enter(); await settle()
    expect(sends('b').map((s) => s.body)).toEqual([expect.objectContaining({ text: 'hello' })])
    expect((sends('b')[0].body as { file?: unknown }).file).toBeUndefined()
  })
})

/** A browser that can record, as far as the recorder here asks. */
class Recorder { static isTypeSupported = () => true; mimeType = 'audio/webm'; onstop: (() => void) | null = null; start() {} stop() { this.onstop?.() } }
class Sound { createAnalyser() { return { getByteTimeDomainData() {} } } createMediaStreamSource() { return { connect() {} } } close() { return Promise.resolve() } }

describe('the microphone', () => {
  it('is let go of when the chat was left before the browser gave it', async () => {
    const stop = vi.fn()
    let give = (_: unknown) => {}
    vi.stubGlobal('MediaRecorder', Recorder)
    vi.stubGlobal('AudioContext', Sound)
    Object.assign(navigator, { mediaDevices: { getUserMedia: () => new Promise((r) => { give = r }) } })
    const { unmount } = show(); await settle(5)
    await open('Chat a')
    fireEvent.click(screen.getByRole('button', { name: /record/i })); await settle()
    unmount()
    await act(async () => give({ getTracks: () => [{ stop }] }))
    expect(stop).toHaveBeenCalledOnce()
  })

  it('is let go of when the chat is left while it records, and the recording waits in that chat', async () => {
    const stop = vi.fn()
    vi.stubGlobal('MediaRecorder', class extends Recorder { ondataavailable: ((e: { data: Blob }) => void) | null = null; stop() { this.ondataavailable?.({ data: new Blob(['sound']) }); super.stop() } })
    vi.stubGlobal('AudioContext', Sound)
    Object.assign(navigator, { mediaDevices: { getUserMedia: async () => ({ getTracks: () => [{ stop }] }) } })
    show(); await settle(5)
    await open('Chat a')
    fireEvent.click(screen.getByRole('button', { name: /record/i })); await settle(5)
    await open('Chat b')
    expect(stop).toHaveBeenCalledOnce()
    expect(sends('a')).toHaveLength(0)
    expect(useWaiting.getState()['chat/acc/b/'] ?? []).toHaveLength(0)
    expect(useWaiting.getState()['chat/acc/a/']).toEqual([expect.objectContaining({ kind: 'voice' })])
  })

  describe('while it records', () => {
    let now: Rec
    class Rec extends Recorder {
      state = 'recording'
      ondataavailable: ((e: { data: Blob }) => void) | null = null
      constructor() { super(); now = this }
      private then = () => {}
      addEventListener(_: string, then: () => void) { this.then = then }
      pause() { this.state = 'paused' }
      resume() { this.state = 'recording' }
      requestData() { this.ondataavailable?.({ data: new Blob(['half']) }); this.then() }
      ends(sound: string) { this.state = 'inactive'; this.ondataavailable?.({ data: new Blob(sound ? [sound] : []) }); this.onstop?.() }
      stop() { if (this.state === 'inactive') throw new DOMException('It has ended.', 'InvalidStateError'); this.ends('sound') }
    }
    const letGo = vi.fn(), track = { stop: letGo, enabled: true }
    beforeEach(async () => {
      letGo.mockClear()
      track.enabled = true
      vi.stubGlobal('MediaRecorder', Rec)
      vi.stubGlobal('AudioContext', Sound)
      URL.createObjectURL = () => 'blob:sound'
      URL.revokeObjectURL = () => {}
      Object.assign(navigator, { mediaDevices: { getUserMedia: async () => ({ getTracks: () => [track] }) } })
      core.reply('POST', /^\/linked\/acc\/uploads/, () => ({ upload: 'up1' }))
      core.reply('POST', path('a/send$'), () => ({ id: 'sent' }))
      lines.a = [{ ...line('a', 'own', 'Mine', Date.now() - 60_000), mine: true }]
      show(); await settle(5)
      await open('Chat a')
      fireEvent.click(screen.getByRole('button', { name: /record/i })); await settle(5)
    })
    const send = async () => { fireEvent.click(screen.getByRole('button', { name: 'Send the voice message' })); await settle(30) }

    it('and goes away, what was recorded is kept, said so, and can be sent', async () => {
      act(() => now.ends('sound')); await settle(5)
      expect(screen.getByText('The microphone went away. This much was recorded.')).toBeTruthy()
      await send()
      expect(sends('a').map((s) => s.body)).toEqual([expect.objectContaining({ file: expect.anything() })])
      expect(letGo).toHaveBeenCalledOnce()
      expect(screen.queryByRole('button', { name: 'Send the voice message' })).toBeNull()
    })

    it('it can wait, be listened to and go on, and the wait is no part of it', async () => {
      const from = Date.now(), clock = vi.spyOn(Date, 'now').mockReturnValue(from + 2000)
      fireEvent.click(screen.getByRole('button', { name: 'Pause the recording' })); await settle(5)
      expect(track.enabled).toBe(false)
      expect(document.querySelector('.wa__recording audio')!.getAttribute('src')).toBe('blob:sound')
      clock.mockReturnValue(from + 62_000)
      fireEvent.click(screen.getByRole('button', { name: 'Go on recording' })); await settle(5)
      expect([track.enabled, now.state, document.querySelector('.wa__recording audio')]).toEqual([true, 'recording', null])
      clock.mockReturnValue(from + 64_000)
      await send()
      clock.mockRestore()
      expect(sends('a').map((x) => x.body)).toEqual([expect.objectContaining({ file: expect.objectContaining({ seconds: 4 }) })])
    })

    it('and it is thrown away, the next words go into the message box', async () => {
      const away = screen.getByRole('button', { name: 'Throw the recording away' })
      away.focus(); fireEvent.click(away); await settle(30)
      expect((document.activeElement as HTMLElement).tagName).toBe('TEXTAREA')
      expect(letGo).toHaveBeenCalledOnce()
      expect(sends('a')).toHaveLength(0)
    })

    it('and goes away before there is any sound, that is said', async () => {
      act(() => now.ends('')); await settle(5)
      expect(screen.queryByRole('button', { name: 'Send the voice message' })).toBeNull()
      expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['The microphone went away before anything was recorded.'])
      expect(letGo).toHaveBeenCalledOnce()
    })

    it('and a message is being changed, the recording is sent and the change waits', async () => {
      fireEvent.contextMenu(document.getElementById('m-own')!); await settle(5)
      fireEvent.click(await screen.findByRole('menuitem', { name: 'Edit' })); await settle(20)
      await send()
      expect(sends('a')).toHaveLength(1)
      expect(core.all('PATCH', /messages/)).toHaveLength(0)
      expect(screen.getByText('Editing your message')).toBeTruthy()
    })
  })
})
