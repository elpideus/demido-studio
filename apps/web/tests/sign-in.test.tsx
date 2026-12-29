/* Signing in: what a browser that is not let in sees and what it does not, and the screen that sets the ways in up. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { CoreProblem } from '@/data/core'
import { useToasts } from '@/data/toasts'
import { heldUntil, SignInBox } from '@/features/signin/box'
import { FIXED } from '../fixed'
import { feature } from '@/features/signin'
import type { Here, Security } from '@/features/signin/security'
import { FakeCore, Refusal, settle } from './fake-core'

const reload = vi.hoisted(() => vi.fn(async () => true))
vi.mock('@/app/reload', async (own) => ({ ...(await own<object>()), reloadWindow: reload }))

let core: FakeCore
const here = (more: Partial<Here> = {}): Here => ({ host: 'demido.example.test', this_computer: false, passkeys_possible: true, why_no_passkeys: null, passkey: false, password: true, ...more })
const box = async (h: Here) => { core.reply('GET', /^\/sign-in$/, () => h); render(<SignInBox version="0.1.0" />); await settle(20) }
const field = () => screen.getByLabelText('Password') as HTMLInputElement
const code = () => screen.getByLabelText('Code') as HTMLInputElement
const type = (el: HTMLElement, value: string) => fireEvent.change(el, { target: { value } })
const submit = async () => { fireEvent.submit(field().form!); await settle(20) }
beforeEach(() => {
  vi.useRealTimers()
  core = new FakeCore(); reload.mockClear(); useToasts.setState({ toasts: [] })
  core.reply('GET', /^\/settings\/server\.address$/, () => new Refusal(401, 'unauthorized', 'Not signed in.'))
  vi.stubGlobal('PublicKeyCredential', class {})
  Object.defineProperty(navigator, 'credentials', { configurable: true, value: { get: vi.fn(), create: vi.fn() } })
})

describe('a browser that is not let in', () => {
  it('asks the core for nothing but how it can sign in, and shows nothing of the person', async () => {
    await box(here())
    expect(new Set(core.asked.map((a) => a.path))).toEqual(new Set(['/sign-in']))
    expect(screen.getByRole('main', { name: 'Sign in to Demido' })).toBeTruthy()
  })
  it('on this computer is told how it is opened, and has no field to try in', async () => {
    await box(here({ this_computer: true, password: false }))
    expect(screen.getByText('demido open')).toBeTruthy()
    expect(document.querySelector('input')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Look again' }))
    await settle(20)
    expect(screen.getByText('Not signed in yet.')).toBeTruthy()
  })
  it('in the desktop app is not sent to a terminal, whose link opens in another browser', async () => {
    vi.stubGlobal('__DEMIDO_DESKTOP__', { notices: true })
    await box(here({ this_computer: true, password: false }))
    vi.unstubAllGlobals()
    expect(screen.queryByText('demido open')).toBeNull()
    expect(screen.getByText(/Close the app .* and open it again/)).toBeTruthy()
  })
  it('is told how the first way in is made where none is', async () => {
    await box(here({ password: false }))
    expect(screen.getByText('demido open --remote')).toBeTruthy()
    expect(document.querySelector('input')).toBeNull()
  })
  it('has the passkey first and in front of the keyboard, where there is one', async () => {
    await box(here({ passkey: true }))
    const first = screen.getByRole('button', { name: 'Sign in with a passkey' })
    expect(document.activeElement).toBe(first)
    expect(first.compareDocumentPosition(field()) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })
})

describe('the password and the code', () => {
  it('are known to a password manager, and the password can be shown', async () => {
    await box(here())
    expect(document.activeElement).toBe(field())
    expect([field().autocomplete, code().autocomplete, document.querySelector<HTMLInputElement>('[name="username"]')!.autocomplete]).toEqual(['current-password', 'one-time-code', 'username'])
    expect(field().type).toBe('password')
    fireEvent.click(screen.getByRole('button', { name: 'Show the password' }))
    expect(field().type).toBe('text')
  })
  it('say when Caps Lock is on', async () => {
    await box(here())
    fireEvent.keyDown(field(), { key: 'A', modifierCapsLock: true })
    expect(screen.getByText('Caps Lock is on.')).toBeTruthy()
    fireEvent.keyUp(field(), { key: 'a' })
    expect(screen.queryByText('Caps Lock is on.')).toBeNull()
  })
  it('go together, and let the browser in', async () => {
    await box(here())
    core.reply('POST', /^\/sign-in\/password$/, () => true)
    type(field(), 'made up for a test')
    await submit()
    expect(core.all('POST', /password/)).toHaveLength(0)
    type(code(), '123 456')
    await submit()
    expect(core.last('POST', /password/).body).toEqual({ password: 'made up for a test', code: '123456' })
    expect(reload).toHaveBeenCalledOnce()
  })
  it('do not tell which of them was wrong, and ask for the next code', async () => {
    await box(here())
    core.reply('POST', /^\/sign-in\/password$/, () => new Refusal(422, 'invalid', 'The password or the code is not right (a code works once: wait for the next).'))
    type(field(), 'made up for a test'); type(code(), '123456')
    await submit()
    expect(screen.getByRole('alert').textContent).toContain('The password or the code is not right')
    expect([field().getAttribute('aria-invalid'), code().getAttribute('aria-invalid')]).toEqual(['true', 'true'])
    expect(code().value).toBe('')
    expect(document.activeElement).toBe(code())
    expect(reload).not.toHaveBeenCalled()
  })
  it('wait where there were too many tries, and say until when', async () => {
    // Shortly before midnight, when the time to come is another day's.
    vi.setSystemTime(new Date(2026, 11, 29, 23, 55))
    await box(here())
    core.reply('POST', /^\/sign-in\/password$/, () => new Refusal(429, 'too_fast', 'Too many wrong tries from here: try again in 15 minutes.', 900))
    type(field(), 'made up for a test'); type(code(), '123456')
    await submit()
    expect(screen.getByRole('alert').textContent).toContain('Too many wrong tries from here. You can try again at 00:10.')
    type(code(), '654321')
    await submit()
    expect(core.all('POST', /password/)).toHaveLength(1)
  })
  it('take the time to wait from the core’s number, never from its words', () => {
    expect(heldUntil(new CoreProblem('Too many wrong tries from here.', 'too_fast', 429, 61), 0)).toBe(61_000)
    expect(heldUntil(new CoreProblem('Wait 5 minutes.', 'too_fast', 429), 0)).toBeNull()
    expect(heldUntil(new Error('5 minutes'), 0)).toBeNull()
  })
  it('say a wait of seconds in the core’s words, and are open again after it', async () => {
    vi.useFakeTimers()
    try {
      core.reply('GET', /^\/sign-in$/, () => here())
      render(<SignInBox version="0.1.0" />)
      await act(() => vi.advanceTimersByTimeAsync(50))
      core.reply('POST', /^\/sign-in\/password$/, () => new Refusal(429, 'too_fast', 'Wait a moment.', 2))
      type(field(), 'made up for a test'); type(code(), '123456')
      fireEvent.submit(field().form!)
      await act(() => vi.advanceTimersByTimeAsync(50))
      expect(screen.getByRole('alert').textContent).toContain('Wait a moment.')
      await act(() => vi.advanceTimersByTimeAsync(2100))
      type(code(), '654321')
      fireEvent.submit(field().form!)
      await act(() => vi.advanceTimersByTimeAsync(50))
      expect(core.all('POST', /password/)).toHaveLength(2)
    } finally { vi.useRealTimers() }
  })
})

describe('the screen', () => {
  const mine: Security['browsers'][number] = { id: 'b1', name: 'Firefox on Linux', by: 'link', at: '', signed_in_at: 1, used_at: 2, this: true }
  const theirs = (id: string, name: string) => ({ ...mine, id, name, by: 'password' as const, at: 'demido.example.test', this: false })
  const state = (more: Partial<Security> = {}): Security => ({ here: here(), passkeys: [], password: false, code: false, devices: [], browsers: [mine], fresh: true, certificate: null, authority: null, beyond: null, tls: 'lan', ...more })
  const show = async (at: string, s: Security) => {
    core.reply('GET', /^\/security$/, () => s)
    render(<MemoryRouter initialEntries={[`/signing-in${at}`]}><feature.Page /></MemoryRouter>)
    await settle(20)
  }
  const press = async (el: HTMLElement) => { await act(async () => { fireEvent.click(el) }); await settle(20) }
  const passkey = { id: 'k1', name: 'My phone', rp_id: 'demido.example.test', created_at: 1, used_at: null }

  it('has each way in as a place, with what is set up', async () => {
    await show('', state({ passkeys: [passkey], browsers: [mine, theirs('b2', 'Safari on iPhone')] }))
    expect(screen.getByRole('heading', { level: 1 }).textContent).toBe('From elsewhere')
    await press(document.querySelector<HTMLElement>('[data-item="Passkeys"]')!)
    expect(screen.getByText('My phone')).toBeTruthy()
  })
  it('names each browser signed in, says which is this one, and signs one of them out', async () => {
    core.reply('DELETE', /^\/security\/browsers\/b2$/, () => true)
    await show('/browsers', state({ browsers: [mine, theirs('b2', 'Safari on iPhone')] }))
    expect(screen.getByText('Firefox on Linux, this one')).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Sign out Firefox on Linux…' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Sign the others out…' })).toBeNull()
    await press(screen.getByRole('button', { name: 'Sign out Safari on iPhone…' }))
    expect(core.all('DELETE', /browsers/)).toHaveLength(0)
    await press(within(screen.getByRole('dialog')).getByRole('button', { name: 'Sign it out' }))
    expect(core.all('DELETE', /browsers\/b2/)).toHaveLength(1)
  })
  it('signs all the others out at once where there are more', async () => {
    core.reply('POST', /^\/security\/browsers\/sign-out$/, () => 2)
    await show('/browsers', state({ browsers: [mine, theirs('b2', 'Safari on iPhone'), theirs('b3', 'Chrome on Android')] }))
    await press(screen.getByRole('button', { name: 'Sign the others out…' }))
    await press(within(screen.getByRole('dialog')).getByRole('button', { name: 'Sign them out' }))
    expect(core.all('POST', /sign-out/)).toHaveLength(1)
  })
  it('asks before the only way in is removed, and says that it is', async () => {
    core.reply('DELETE', /^\/security\/passkeys\/k1$/, () => true)
    await show('/passkeys', state({ passkeys: [passkey] }))
    await press(screen.getByRole('button', { name: 'Remove My phone…' }))
    expect(screen.getByRole('dialog').textContent).toContain('the only way in from elsewhere')
    expect(core.all('DELETE', /passkeys/)).toHaveLength(0)
    await press(within(screen.getByRole('dialog')).getByRole('button', { name: 'Remove' }))
    expect(core.all('DELETE', /passkeys/)).toHaveLength(1)
  })
  it('changes nothing until this browser has signed in lately, and offers to', async () => {
    await show('/password', state({ fresh: false, password: true, code: true, here: here({ password: true }) }))
    expect((screen.getByLabelText('A new password') as HTMLInputElement).disabled).toBe(true)
    await press(screen.getByRole('button', { name: 'Sign in again…' }))
    expect(within(screen.getByRole('dialog')).getByLabelText('Password')).toBeTruthy()
  })
  it('takes a password of twelve characters or more, as a new one', async () => {
    core.reply('PUT', /^\/security\/password$/, () => true)
    await show('/password', state())
    const f = field()
    expect(f.autocomplete).toBe('new-password')
    type(f, 'elevenchars')
    expect(screen.getByText('1 character more.')).toBeTruthy()
    expect((screen.getByRole('button', { name: 'Set it' }) as HTMLButtonElement).disabled).toBe(true)
    type(f, 'twelve chars')
    await submit()
    expect(core.last('PUT', /password/).body).toEqual({ password: 'twelve chars' })
    expect(f.value).toBe('')
  })
  it('does not read a secret or a pairing code out as the name of a button', async () => {
    core.reply('POST', /^\/security\/code\/start$/, () => ({ address: 'otpauth://x', secret: 'MADEUPSECRET', picture: '<svg xmlns="http://www.w3.org/2000/svg"/>' }))
    await show('/password', state({ password: true }))
    await press(screen.getByRole('button', { name: 'Set it up…' }))
    expect(within(screen.getByRole('dialog')).getByRole('button', { name: 'Copy the secret' })).toBeTruthy()
  })
})

it('is no part of the window that a change made by a model may touch, nor is what covers it', () => {
  const files = Object.keys(import.meta.glob(['../src/features/signin/*', '../src/app/{gate,away,command}.*'])).map((f) => f.replace('../', ''))
  expect(files.length).toBeGreaterThan(10)
  expect(files.filter((f) => !FIXED.includes(f))).toEqual([])
  // What the build does not have, the list does not name.
  const all = new Set(Object.keys(import.meta.glob('../src/**/*')).map((f) => f.replace('../', '')))
  expect(FIXED.filter((f) => !all.has(f))).toEqual([])
})
