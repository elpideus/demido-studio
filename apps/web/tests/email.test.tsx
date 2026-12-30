/* Mail: the message opened is the one pressed last, and nothing takes the place of a message being written without its
   words being kept. */
import { beforeEach, describe, expect, it } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { draftNames, dropDraft } from '@/data/drafts'
import { useToasts } from '@/data/toasts'
import { Email } from '@/features/email'
import { changeFiles, writtenNow } from '@/features/email/writing'
import { MemoryRouter } from 'react-router'
import { FakeCore, LATER, Refusal, settle } from './fake-core'

let core: FakeCore
const account = { id: 'me', address: 'me@example.com', label: 'Me', preset: 'other', incoming: 'imap', has_labels: false, imap_host: 'h', imap_port: 1, smtp_host: 'h', smtp_port: 1, username: 'me', password: null }
const mail = (uid: number) => ({ account: 'me', folder: 'INBOX', uid, from: `Person ${uid} <p${uid}@example.com>`, to: 'me@example.com', cc: '', subject: `Subject ${uid}`, date: uid, seen: true, size: 1, flagged: false })
const opened = (uid: number) => ({ ...mail(uid), text: `The words of ${uid}`, files: [], message_id: `<${uid}>`, references: [], labels: [] })
const show = async () => { const r = render(<MemoryRouter><Email /></MemoryRouter>); await settle(5); return r }
const press = async (name: string | RegExp) => { fireEvent.click(screen.getAllByRole('button', { name })[0]); await settle(5) }
const body = () => screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Message' })
const drafts = () => core.all('PUT', /drafts$/).map((a) => a.body as { id: string; text: string })

beforeEach(() => {
  core = new FakeCore()
  for (const name of draftNames('')) dropDraft(name)
  useToasts.setState({ toasts: [] })
  core.reply('GET', /^\/(local-)?models|^\/providers/, () => [])
  core.reply('GET', /^\/email\/accounts$/, () => [account])
  core.reply('GET', /\/snoozed$|^\/email\/outbox$/, () => [])
  core.reply('GET', /folders(\?fresh=true)?$/, () => [{ name: 'INBOX', role: 'inbox' }, { name: 'Other', role: null }])
  core.reply('GET', /drafts$/, () => [])
  core.reply('GET', /\/messages\?/, (_, p) => (p.includes('Other') ? [] : [mail(1), mail(2)]))
  core.reply('GET', /\/messages\/\d/, (_, p) => opened(Number(p.match(/messages\/(\d)/)![1])))
  core.reply('PUT', /drafts$/, (b) => ({ ...(b as object), updated_at: 1, on_server: false }))
})

describe('opening mail', () => {
  it('shows the message pressed last, whichever answer comes first', async () => {
    core.reply('GET', /\/messages\/\d/, () => LATER)
    await show()
    await press(/Subject 1/); const first = core.last('GET', /messages\/1/)
    await press(/Subject 2/)
    await core.last('GET', /messages\/2/).answer(opened(2))
    await first.answer(opened(1))
    expect(screen.getByText('The words of 2')).toBeTruthy()
    expect(screen.queryByText('The words of 1')).toBeNull()
  })

  it('never shows one folder’s messages in another', async () => {
    core.reply('GET', /\/messages\?/, () => LATER)
    await show()
    const inbox = core.last('GET', /messages\?folder=INBOX&many=50$/)
    await press('Other')
    await core.last('GET', /messages\?folder=Other&many=50$/).answer([])
    await inbox.answer([mail(1)])
    expect(screen.queryByText('Subject 1')).toBeNull()
  })

  it('goes further back when it is asked to, for as long as the server has more', async () => {
    const all = Array.from({ length: 70 }, (_, i) => mail(i + 1))
    core.reply('GET', /\/messages\?/, (_, path) => all.slice(0, Number(/many=(\d+)/.exec(path)![1])))
    await show()
    expect(screen.queryByText('Subject 60')).toBeNull()
    await press('Show older mail')
    expect(core.last('GET', /fresh=true/).path).toContain('many=100')
    expect(screen.getByText('Subject 60')).toBeTruthy()
    expect(screen.queryByText('Show older mail')).toBeNull()
  })
})

describe('the message being written', () => {
  it('is kept as a draft when another takes its place', async () => {
    await show()
    await press('Write')
    fireEvent.change(body(), { target: { value: 'A long email' } })
    await press(/Subject 1/)
    await press('Reply')
    expect(drafts()).toEqual([expect.objectContaining({ text: 'A long email' })])
    expect(body().value).toContain('The words of 1')
  })

  it('is not kept when nothing was written in it', async () => {
    await show()
    await press(/Subject 1/); await press('Reply')
    await press(/Subject 2/); await press('Reply')
    expect(drafts()).toHaveLength(0)
  })

  it('stays in this browser when it could not be kept, to be opened again', async () => {
    core.reply('PUT', /drafts$/, () => new Refusal(500, 'internal', 'No.'))
    await show()
    await press('Write')
    fireEvent.change(body(), { target: { value: 'Do not lose me' } })
    await press('Close and keep as a draft')
    expect(screen.queryByRole('textbox', { name: 'Message' })).toBeNull()
    const said = useToasts.getState().toasts.find((t) => t.action?.label === 'Open it')!
    await act(async () => said.action!.run())
    expect(body().value).toBe('Do not lose me')
  })

  it('is there again after the screen was left', async () => {
    const { unmount } = await show()
    await press('Write')
    fireEvent.change(body(), { target: { value: 'half' } })
    unmount()
    await show()
    expect(body().value).toBe('half')
  })

  it('has the words typed while a file was read', async () => {
    await show()
    await press('Write')
    const key = writtenNow()!.key
    fireEvent.change(body(), { target: { value: 'typed meanwhile' } })
    act(() => { changeFiles(key, (was) => [...was, { name: 'a.pdf', content_type: null, base64: '', size: 1 }]) })
    expect(body().value).toBe('typed meanwhile')
    expect(screen.getByText('a.pdf')).toBeTruthy()
  })

  it('is sent once', async () => {
    core.reply('POST', /send$/, () => LATER)
    await show()
    await press('Write')
    fireEvent.change(screen.getByPlaceholderText(/name@example.com/), { target: { value: 'you@example.com' } })
    fireEvent.change(body(), { target: { value: 'hello' } })
    // It has no subject: the window asks once whether that is meant.
    await press('Send')
    const send = screen.getAllByRole('button', { name: /^Send/ }).at(-1)!
    fireEvent.click(send); fireEvent.click(send); await settle()
    expect(core.all('POST', /send$/)).toHaveLength(1)
    await core.last('POST', /send$/).answer({ id: 'x', account: 'me', to: 'you@example.com', cc: '', bcc: '', subject: '', text: 'hello', files: [], state: 'waiting', due_at: Date.now() + 10_000, later: false, made_at: 1, tries: 0, problem: null, looked: false })
    expect(writtenNow()).toBeNull()
  })
})
