/* Mail as people use it: conversations, what a row says, snooze and undo, sending that can be had back, mail with its own
   layout, the people, folders and rules. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { draftNames, dropDraft } from '@/data/drafts'
import { useToasts } from '@/data/toasts'
import { useDesk } from '@/desktop/store'
import { Email } from '@/features/email'
import { misleads } from '@/features/email/letter'
import { signed, type Summary } from '@/features/email/words'
import { times } from '@/features/email/when'
import { FakeCore, Refusal, settle } from './fake-core'

let core: FakeCore
let mails: Summary[] = []
let out: object[] = []
const NOW = Date.now(), DAY = 86_400_000
const account = { id: 'me', address: 'me@example.com', label: 'Me', preset: 'other', incoming: 'imap', has_labels: false, imap_host: 'h', imap_port: 1, smtp_host: 'h', smtp_port: 1, username: 'me', password: null, name: 'Mo', signature: 'Mo\nGarden club', models: 'first', checked_at: NOW, problem: null }
const mail = (uid: number, more: Partial<Summary> = {}): Summary => ({ account: 'me', folder: 'INBOX', uid, validity: 7, from: `Person ${uid} <p${uid}@example.com>`, to: 'me@example.com', cc: '', subject: `Subject ${uid}`, date: NOW - DAY + uid * 60_000, seen: true, size: 1, flagged: false, preview: `First words of ${uid}`, thread: `t${uid}`, ...more })
const FOLDERS = [{ name: 'INBOX', role: 'inbox', unseen: 12, total: 40, delim: '/' }, { name: 'Sent', role: 'sent', unseen: 0, total: 9, delim: '/' }, { name: 'Archive', role: 'archive', unseen: 2, total: 9, delim: '/' }, { name: 'Junk', role: 'junk', unseen: 0, total: 3, delim: '/' }, { name: 'Bin', role: 'trash', unseen: 0, total: 3, delim: '/' }, { name: 'Garden', role: null, unseen: 3, total: 4, delim: '/' }, { name: 'Garden/Beans', role: null, unseen: 0, total: 1, delim: '/' }]
const waiting = (more: object = {}) => ({ id: 'o1', account: 'me', to: 'Ada <ada@example.org>', cc: '', bcc: '', subject: 'Plan', text: 'hello', files: [], state: 'waiting', due_at: NOW + 10_000, later: false, made_at: NOW, tries: 0, problem: null, looked: false, ...more })
const show = async (at = '/email/me/INBOX') => { const r = render(<MemoryRouter initialEntries={[at]}><Email /></MemoryRouter>); await settle(10); return r }
const press = async (name: string | RegExp, last = false) => { const all = screen.getAllByRole('button', { name }); fireEvent.click(all.at(last ? -1 : 0)!); await settle(5) }
const pick = async (name: string | RegExp) => { fireEvent.click(await screen.findByRole('menuitem', { name })); await settle(5) }
const said = () => useToasts.getState().toasts.filter((t) => !t.leaving)
const undo = async () => { await act(async () => said().at(-1)!.action!.run()); await settle(5) }
const rows = () => [...document.querySelectorAll<HTMLElement>('.scr__mid .d-item[data-id]')]
const at = (uid: number) => `/email/me/INBOX?m=${encodeURIComponent(`me/INBOX/${uid}`)}&v=7`

beforeEach(() => {
  core = new FakeCore()
  localStorage.clear()
  for (const name of draftNames('')) dropDraft(name)
  useToasts.setState({ toasts: [] })
  mails = [mail(3, { seen: false, has_files: true, answered: true, flagged: true }), mail(2), mail(1, { thread: 't3', from: 'Mo <me@example.com>', subject: 'Subject 3' })]
  out = []
  core.reply('GET', /^\/(local-)?models|^\/providers/, () => [])
  core.reply('GET', /^\/settings/, () => ({}))
  core.reply('GET', /^\/email\/accounts$/, () => [account])
  core.reply('GET', /folders(\?fresh=true)?$/, () => FOLDERS)
  core.reply('GET', /drafts$|\/snoozed$|^\/email\/rules$/, () => [])
  core.reply('GET', /^\/email\/outbox$/, () => out)
  core.reply('GET', /\/conversation\?/, (_, p) => mails.filter((m) => p.endsWith(`thread=${m.thread}`)).sort((a, b) => a.date! - b.date!))
  core.reply('GET', /\/messages\?/, (_, p) => (p.includes('INBOX') ? mails : []))
  core.reply('GET', /\/messages\/\d+\?/, (_, p) => { const m = mails.find((x) => x.uid === Number(/messages\/(\d+)/.exec(p)![1]))!; return { ...m, text: `The words of ${m.uid}`, files: [], message_id: `<${m.uid}>`, references: [], labels: [], layout: m.uid === 2 } })
  core.reply('GET', /\/layout\?/, (_, p) => ({ html: '<p>Made</p>', css: '', away: p.includes('pictures=true') ? 0 : 2, sites: ['cdn.example'], trackers: 1, loaded: p.includes('pictures=true'), always: false }))
  core.reply('POST', /\/chosen\/(flags|snooze)$|moved\/back$|folders\/(read|delete)$/, () => true)
  core.reply('POST', /\/chosen\/(move|delete)$/, (b) => { const moved = { from: 'INBOX', to: 'Archive', uids: [51], validity: 1, ids: ['<3>'], count: 1 }; return (b as { to?: string }).to ? moved : { moved_to: 'Bin', moved: { ...moved, to: 'Bin' } } })
  core.reply('PUT', /drafts$/, (b) => ({ ...(b as object), updated_at: 1, on_server: false }))
})

describe('a row', () => {
  it('is a conversation, with a line of its text and the signs of its messages', async () => {
    await show()
    expect(rows()).toHaveLength(2)
    const first = within(rows()[0]!)
    expect(first.getByText('First words of 3')).toBeTruthy()
    expect(first.getByTitle('2 messages')).toBeTruthy()
    for (const sign of ['With files', 'Answered', 'Starred', 'Not read']) expect(first.getByRole('img', { name: sign })).toBeTruthy()
    expect(within(rows()[1]!).queryByRole('img', { name: 'With files' })).toBeNull()
  })
  it('says the number of what is not read as the server has it, for each folder', async () => {
    await show()
    const place = (name: RegExp) => screen.getAllByRole('button', { name }).find((b) => b.classList.contains('d-place'))!.textContent
    expect(place(/^Inbox/)).toContain('12')
    expect(place(/^Garden/)).toContain('3')
    expect(place(/^Beans/), 'a folder in another is called by its own name').toBe('Beans')
  })
})

describe('labels', () => {
  it('are made where they are put on, and the message has the new one at once', async () => {
    core.reply('GET', /^\/email\/accounts$/, () => [{ ...account, preset: 'gmail', has_labels: true }])
    core.reply('POST', /\/folders$/, () => '"Bills"')
    core.reply('POST', /\/chosen\/labels$/, () => ['INBOX', 'Bills'])
    await show(at(2))
    await press(/^What to do with/)
    expect(screen.getByRole('menuitem', { name: /^Archive/ }).textContent, 'the letter that does it').toContain('E')
    await pick('Labels'); await settle(60)
    await pick('New label…')
    fireEvent.change(screen.getByRole('textbox', { name: 'Name' }), { target: { value: 'Bills' } })
    await press('Make it'); await settle(10)
    expect(core.last('POST', /\/chosen\/labels$/).body).toMatchObject({ uids: [2], add: ['Bills'], remove: [] })
    expect(within(document.querySelector<HTMLElement>('.scr__main')!).getByText('Bills')).toBeTruthy()
  })
})

describe('an account that cannot be reached', () => {
  it('is said once, by one name, with the way to its settings', async () => {
    const shop = { ...account, id: 'shop', address: 'shop@example.com', label: 'Shop', problem: 'refused' }
    core.reply('GET', /^\/email\/accounts$/, () => [account, shop])
    core.reply('GET', /accounts\/shop\/(folders|messages)/, (_, p) => { return p.includes('fresh=true') ? new Refusal(400, 'invalid', 'imap.example.com refused the sign-in (Invalid credentials).') : [] })
    await show('/email')
    expect(screen.getAllByText(/refused the sign-in/)).toHaveLength(1)
    expect(screen.getByText(/New mail could not be read/).textContent).toContain('Shop: imap.example.com refused')
    await press('Its settings')
    expect(within(screen.getByRole('dialog')).getByText('shop@example.com')).toBeTruthy()
  })
})

describe('dragging', () => {
  const data = () => { const kept: Record<string, string> = {}; return { setData: (k: string, v: string) => { kept[k] = v }, getData: (k: string) => kept[k] ?? '', get types() { return Object.keys(kept) }, effectAllowed: '', dropEffect: '' } }
  const place = (name: RegExp) => screen.getAllByRole('button', { name }).find((b) => b.classList.contains('d-place'))!
  it('puts a conversation into the folder it is let go on, and nothing where it already is', async () => {
    await show()
    const dataTransfer = data()
    fireEvent.dragStart(rows()[0]!.closest('[draggable]')!, { dataTransfer })
    expect(fireEvent.dragOver(place(/^Inbox/), { dataTransfer }), 'it is there already').toBe(true)
    expect(fireEvent.dragOver(place(/^Garden/), { dataTransfer }), 'it is taken').toBe(false)
    expect(place(/^Garden/).closest('[data-over]')).toBeTruthy()
    fireEvent.drop(place(/^Garden/), { dataTransfer }); await settle(5)
    expect(core.all('POST', /chosen\/move$/).map((c) => c.body)).toEqual([expect.objectContaining({ folder: 'INBOX', uids: expect.arrayContaining([3, 1]), to: 'Garden' })])
  })
  it('takes nothing that is not mail', async () => {
    await show()
    const dataTransfer = data(); dataTransfer.setData('Files', '')
    expect(fireEvent.dragOver(place(/^Garden/), { dataTransfer })).toBe(true)
  })
})

describe('adding an account', () => {
  const start = async (address: string) => {
    await show()
    await press(/another account, or add one/); await pick('Add an account…')
    const field = screen.getByLabelText('Address')
    fireEvent.change(field, { target: { value: address } }); fireEvent.blur(field); await settle(20)
  }
  const value = (name: RegExp) => screen.getByLabelText<HTMLInputElement>(name).value
  it('finds the servers of an address by its domain alone, and what is typed stays', async () => {
    core.reply('GET', /^\/email\/servers/, () => ({ imap: 'imap.herons.example:993', pop3: 'pop.herons.example:995', smtp: 'smtp.herons.example:587', username: 'name', from: 'provider', own_sign_in: false }))
    core.reply('POST', /^\/email\/accounts$/, (b) => ({ ...account, ...(b as object), id: 'new', password: { kept_in: 'file' } }))
    await start('ada@herons.example')
    expect(core.all('GET', /^\/email\/servers/).map((c) => c.path)).toEqual(['/email/servers?of=herons.example'])
    expect(value(/^Server for incoming mail/)).toBe('imap.herons.example:993')
    fireEvent.change(screen.getByLabelText(/^Server for outgoing mail/), { target: { value: 'mine.example:465' } })
    fireEvent.change(screen.getByLabelText(/^Password/), { target: { value: 'secret words' } })
    await press('Check and add')
    expect(core.all('POST', /^\/email\/accounts$/)[0]!.body).toMatchObject({ imap_host: 'imap.herons.example', imap_port: 993, smtp_host: 'mine.example', smtp_port: 465, username: 'ada' })
  })
  it('says so when they are not found, and when only the service’s own page lets anybody in', async () => {
    core.reply('GET', /^\/email\/servers/, (_, p) => ({ imap: null, pop3: null, smtp: null, username: null, from: p.includes('own') ? 'list' : null, own_sign_in: p.includes('own') }))
    await start('ada@nowhere.example')
    expect(screen.getByText(/The servers of nowhere.example were not found/)).toBeTruthy()
    const field = screen.getByLabelText('Address')
    fireEvent.change(field, { target: { value: 'ada@own.example' } }); fireEvent.blur(field); await settle(20)
    expect(screen.getByText(/only through its own sign-in page/)).toBeTruthy()
  })
})

describe('another address of an account', () => {
  it('is the one that answers what was written to it, and can be chosen', async () => {
    const two = { ...account, also: ['shop@example.com'] }
    core.reply('GET', /^\/email\/accounts$/, () => [two])
    mails = [mail(1, { to: 'Shop <shop@example.com>, bo@example.com' })]
    core.reply('POST', /\/send$/, (b) => waiting(b as object))
    await show(at(1))
    await press('Reply to everyone')
    expect(screen.getByRole('combobox', { name: 'From' }).textContent).toContain('shop@example.com')
    await press(/^Send/)
    if (!core.all('POST', /\/send$/).length) await press(/^Send/, true)
    expect(core.all('POST', /\/send$/)[0]!.body).toMatchObject({ from: 'shop@example.com', to: 'p1@example.com', cc: 'bo@example.com' })
  })
})

describe('a window of its own', () => {
  it('is what a message pressed twice opens in, and where its menu puts it', async () => {
    useDesk.setState({ wins: [] })
    await show()
    fireEvent.doubleClick(rows()[1]!.querySelector('.d-row')!); await settle(5)
    expect(useDesk.getState().wins.map((w) => w.path)).toEqual([expect.stringMatching(/^\/email\/me\/INBOX\?m=me%2FINBOX%2F2/)])
    fireEvent.contextMenu(rows()[0]!.querySelector('.d-row')!); await settle(5)
    await pick('Open in a new window')
    expect(useDesk.getState().wins).toHaveLength(2)
    useDesk.setState({ wins: [] })
  })
})

describe('a conversation', () => {
  it('is read as one: what is not read is open, the rest is folded and opens where it is', async () => {
    mails[2]!.seen = true
    await show(at(3))
    expect(screen.getByText('The words of 3')).toBeTruthy()
    expect(screen.queryByText('The words of 1')).toBeNull()
    await press(/^You/)
    expect(screen.getByText('The words of 1')).toBeTruthy()
    expect(screen.getByText('The words of 3')).toBeTruthy()
  })
  it('is put away whole, and comes back whole', async () => {
    await show(at(3))
    await press('Move to the archive')
    expect(core.last('POST', /chosen\/move$/).body).toEqual({ folder: 'INBOX', validity: 7, uids: [3, 1], to: 'Archive' })
    expect(rows()).toHaveLength(1)
    await undo()
    expect(core.last('POST', /moved\/back$/).body).toMatchObject({ from: 'INBOX', to: 'Archive', uids: [51] })
  })
})

describe('moving mail', () => {
  it('to the trash can be undone, also with a key', async () => {
    await show(at(2))
    fireEvent.keyDown(document.querySelector('.mail__open')!, { key: '#' }); await settle(5)
    expect(said().at(-1)!.text).toBe('Moved to Trash.')
    fireEvent.keyDown(document.body, { key: 'z' }); await settle(20)
    expect(core.last('POST', /moved\/back$/).body).toMatchObject({ to: 'Bin' })
    expect(said().filter((t) => !t.leaving && t.action)).toHaveLength(0)
  })
  it('leaves the keyboard on what stands in its place, and closing what one wrote on the message', async () => {
    await show(at(2))
    await press('Reply')
    act(() => screen.getByRole('textbox', { name: 'Message' }).focus())
    await press('Close and keep as a draft'); await settle(60)
    expect(document.activeElement).toBe(document.querySelector('article.mail__open'))
    fireEvent.keyDown(document.activeElement!, { key: '#' }); await settle(60)
    expect(document.activeElement?.closest('.d-item')).toBe(rows()[0])
    fireEvent.keyDown(document.activeElement!, { key: '?' }); await settle(5)
    expect(screen.getByRole('dialog', { name: 'Keys for mail' })).toBeTruthy()
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' }); await settle(20)
    fireEvent.keyDown(rows()[0]!.querySelector('.d-row')!, { key: 'z' }); await settle(20)
    expect(core.all('POST', /moved\/back$/)).toHaveLength(1)
  })
  it('that did not work says so, and the mail is there again', async () => {
    core.reply('POST', /chosen\/move$/, () => new Refusal(409, 'conflict', 'The folder was numbered again.'))
    await show(at(2))
    await press('Move to the archive')
    expect(said().at(-1)!.text).toContain('numbered again')
    await settle(80)
    expect(rows()).toHaveLength(2)
  })
  it('until later says when it is back', async () => {
    await show(at(2))
    fireEvent.keyDown(document.querySelector('.mail__open')!, { key: 'b' }); await settle(5)
    await press('Snooze', true)
    const body = core.last('POST', /chosen\/snooze$/).body as { until: number; uids: number[] }
    expect(body.uids).toEqual([2])
    expect(body.until).toBeGreaterThan(NOW)
    await undo()
    expect(core.last('POST', /chosen\/snooze$/).body).toMatchObject({ until: null })
  })
})

describe('sending', () => {
  const write = async (text = 'hello') => {
    await press('Write')
    fireEvent.change(screen.getByRole('combobox', { name: 'To' }), { target: { value: 'ada@example.org, ' } })
    fireEvent.change(screen.getByRole('textbox', { name: 'Subject' }), { target: { value: 'Plan' } })
    const box = screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Message' })
    fireEvent.change(box, { target: { value: text + box.value } })
    await settle(5)
  }
  it('goes at once, signed, and can be had back while it waits', async () => {
    core.reply('POST', /\/send$/, () => waiting())
    core.reply('POST', /outbox\/o1\/back$/, () => ({ id: 'd1', to: 'ada@example.org', cc: '', bcc: '', subject: 'Plan', text: 'hello', in_reply_to: null, references: [], updated_at: 1, on_server: false }))
    await show()
    await write()
    await press('Send')
    const body = core.last('POST', /\/send$/).body as { text: string; key: string; at: unknown }
    expect(body.text).toBe('hello\n\n-- \nMo\nGarden club')
    expect(body.key).toBeTruthy()
    expect(said().at(-1)!.text).toMatch(/^Sending to Ada/)
    await undo()
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Message' }).value).toBe('hello')
  })
  it('goes to those it was changed to, where the first answer never came', async () => {
    const taken: object[] = [], back = { id: 'd1', to: 'ada@example.org', cc: '', bcc: '', subject: 'Plan', text: 'hello', in_reply_to: null, references: [], updated_at: 1, on_server: false }
    let answers = false
    core.reply('POST', /outbox\/o1\/back$/, () => { taken.length = 0; return back })
    // The same key given twice is the mail that is there already.
    core.reply('POST', /\/send$/, (b) => {
      const it = b as { from: string | null; at: number | null; files: { name: string }[] }
      if (!taken.length) taken.push(waiting({ ...it, from: it.from ?? '', files: it.files.map((f) => f.name), later: it.at !== null, due_at: it.at ?? NOW + 10_000 }))
      return answers ? taken[0] : new Refusal(503, 'gone', 'No answer.')
    })
    await show()
    await write()
    await press('Cc Bcc')
    const bcc = () => screen.getByRole('combobox', { name: /^Bcc/ })
    fireEvent.change(bcc(), { target: { value: 'eve@example.org, ' } }); await settle(5)
    await press('Send')
    expect(said().at(-1)!.text).toMatch(/^Not sent/)
    answers = true
    await press('Take eve@example.org out of Bcc')
    fireEvent.change(bcc(), { target: { value: 'bob@example.org, ' } }); await settle(5)
    await press('Send')
    expect(core.all('POST', /outbox\/o1\/back$/)).toHaveLength(1)
    expect(taken).toMatchObject([{ bcc: 'bob@example.org' }])
  })
  it('asks first where a file seems forgotten', async () => {
    await show()
    await write('The plan is attached.')
    await press('Send')
    expect(core.all('POST', /\/send$/)).toHaveLength(0)
    expect(screen.getByText(/none is attached/)).toBeTruthy()
  })
  it('does not call words under the signature nothing', async () => {
    await show()
    await write('')
    await press('Send')
    expect(screen.getByText(/You wrote nothing in it/)).toBeTruthy()
    await press('Back to it')
    const box = screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Message' })
    fireEvent.change(box, { target: { value: `${box.value}\nSee you there.` } }); await settle(5)
    core.reply('POST', /\/send$/, (b) => waiting(b as object))
    await press('Send')
    expect(core.all('POST', /\/send$/)).toHaveLength(1)
  })
  it('says what is not known, and does not send twice without asking', async () => {
    out = [waiting({ state: 'unknown', problem: 'The connection broke.', looked: true })]
    core.reply('POST', /outbox\/o1\/(send|went)$/, () => waiting())
    await show('/email/outbox')
    expect(screen.getAllByText(/It is not known whether it went/).length).toBeGreaterThan(0)
    await press('Send it again…')
    expect(core.all('POST', /outbox\/o1\/send$/)).toHaveLength(0)
    await press('Cancel')
    await press('It went')
    expect(core.all('POST', /outbox\/o1\/went$/)).toHaveLength(1)
  })
})

describe('mail with its own layout', () => {
  const frame = () => document.querySelector<HTMLIFrameElement>('iframe.mail__frame')!
  const tell = async (m: object) => { await act(async () => { window.dispatchEvent(new MessageEvent('message', { data: { mail: m }, source: frame().contentWindow })) }); await settle(5) }
  it('is in a frame that may do nothing of Demido, with no picture loaded until it is asked for', async () => {
    await show(at(2))
    expect(frame().getAttribute('sandbox')).toBe('allow-scripts')
    expect(frame().getAttribute('src')).toBe('/mail-frame')
    expect(screen.getByText('2 pictures not loaded')).toBeTruthy()
    expect(core.all('GET', /pictures=true/)).toHaveLength(0)
    await press('Load them')
    expect(core.all('GET', /pictures=true/)).toHaveLength(1)
    expect(screen.queryByText('2 pictures not loaded')).toBeNull()
  })
  it('says which pictures could not be had, and asks again when told to', async () => {
    let missing = 1
    core.reply('GET', /messages\/2\/layout/, (_, path) => ({ html: '<p>hello</p>', css: '', away: path.includes('pictures=true') ? missing : 1, sites: ['shop.example'], trackers: 0, loaded: path.includes('pictures=true'), always: false }))
    await show(at(2))
    await press('Load it')
    expect(screen.getByText('A picture could not be loaded.')).toBeTruthy()
    missing = 0
    await press('Try again')
    expect(screen.queryByText('A picture could not be loaded.')).toBeNull()
  })
  it('opens a link only where it says it leads', async () => {
    const opened = vi.spyOn(window, 'open').mockReturnValue(null)
    await show(at(2))
    await tell({ open: 'https://evil.example/login', words: 'www.bank.example' })
    expect(opened).not.toHaveBeenCalled()
    expect(screen.getByText('https://evil.example/login')).toBeTruthy()
    await press('Stay here')
    await tell({ open: 'https://shop.example/a', words: 'See the offers' })
    expect(opened).toHaveBeenCalledWith('https://shop.example/a', '_blank', expect.any(String))
    await tell({ open: 'javascript:alert(1)', words: 'x' })
    expect(opened).toHaveBeenCalledTimes(1)
    opened.mockRestore()
  })
  it('is no news from anybody else', async () => {
    await show(at(2))
    await act(async () => { window.dispatchEvent(new MessageEvent('message', { data: { mail: { tall: 5000 } }, source: window })) })
    expect(frame().style.height).toBe('120px')
    await tell({ tall: 900 })
    expect(frame().style.height).toBe('900px')
  })
  it('gives Demido its own keys, and takes no other with Ctrl from a mail', async () => {
    await show(at(2))
    const heard: string[] = [], hears = (e: KeyboardEvent) => { heard.push(`${e.ctrlKey ? 'Ctrl+' : ''}${e.altKey ? 'Alt+' : ''}${e.key}`) }
    window.addEventListener('keydown', hears)
    try {
      await tell({ key: 'k', ctrl: true }); await tell({ key: 'ArrowLeft', ctrl: true, alt: true }); await tell({ key: 'w', ctrl: true }); await tell({ key: 'm', alt: true })
      expect(heard).toEqual(['Ctrl+k', 'Ctrl+Alt+ArrowLeft'])
    } finally { window.removeEventListener('keydown', hears) }
  })
  it('can be read as text', async () => {
    await show(at(2))
    await press('What to do with “Subject 2”')
    fireEvent.click(await screen.findByRole('menuitemcheckbox', { name: /Show it as text/ })); await settle(5)
    expect(frame()).toBeNull()
    expect(screen.getByText('The words of 2')).toBeTruthy()
  })
  it('knows a link that says one site and opens another', () => {
    expect([misleads('https://click.shop.example/x', 'www.shop.example'), misleads('https://evil.example', 'https://bank.example/login'), misleads('https://a.co.uk/', 'b.co.uk'), misleads('https://evil.example', 'Read more')]).toEqual([false, true, true, false])
    // With a sign in it that nobody sees.
    expect(['www.bank\u200b.example', '\u200ebank.example', 'https://bank.exam\u00adple/login', 'bank\u034f.example', 'shop.evil\u2060.example'].map((words) => misleads('https://evil.example/login', words))).toEqual([true, true, true, true, false])
  })
})

describe('the people', () => {
  it('are the person’s own list and those they write with, and one can be blocked', async () => {
    core.reply('GET', /^\/email\/people\?/, () => [{ name: 'Ada', address: 'ada@example.org', note: 'Sister', mine: true, written: 4, last_at: NOW, pictures: false, blocked: false }, { name: '', address: 'shop@example.net', note: '', mine: false, written: 0, last_at: NOW, pictures: false, blocked: false }])
    core.reply('POST', /^\/email\/people\//, () => true)
    await show('/email/people')
    expect(screen.getByText('My people')).toBeTruthy()
    await press(/^Ada/)
    expect(screen.getByText('Sister')).toBeTruthy()
    fireEvent.click(screen.getByRole('switch', { name: 'Load the pictures in their mail' })); await settle(5)
    expect(core.last('POST', /people\/ada%40example.org$/).body).toEqual({ pictures: true })
  })
})

describe('folders and rules', () => {
  it('makes a folder in another', async () => {
    core.reply('POST', /\/folders$/, () => 'Garden/Peas')
    await show('/email/me/Garden')
    await press(/^More for (the list|Garden|this list)|^Sort/)
    await pick('New folder in it…')
    fireEvent.change(screen.getByRole('textbox', { name: 'Name' }), { target: { value: 'Peas' } })
    await press('Make it')
    expect(core.last('POST', /\/folders$/).body).toEqual({ name: 'Peas', within: 'Garden' })
  })
  it('keeps a rule only once it says which mail and what happens to it', async () => {
    core.reply('PUT', /^\/email\/rules$/, (b) => ({ ...(b as object), id: 'r1' }))
    core.reply('POST', /rules\/r1\/now$/, () => 2)
    await show()
    await press(/^Mail from Me/)
    await pick('Rules for new mail…')
    await press('New rule')
    const keep = () => screen.getByRole<HTMLButtonElement>('button', { name: 'Keep the rule' })
    fireEvent.change(screen.getByRole('textbox', { name: 'From' }), { target: { value: 'shop@example.net' } })
    expect(keep().disabled).toBe(true)
    fireEvent.change(screen.getByRole('combobox', { name: 'Then it goes to' }), { target: { value: 'Garden' } })
    expect(keep().disabled).toBe(false)
    await press('Keep the rule')
    expect(core.last('PUT', /rules$/).body).toMatchObject({ from: 'shop@example.net', move_to: 'Garden', on: true })
    expect(core.all('POST', /rules\/r1\/now$/)).toHaveLength(1)
  })
})

describe('words', () => {
  it('puts a signature over what is quoted, and another in its place', () => {
    const answer = 'Yes.\n\nOn Monday, Ada wrote:\n> Will you?'
    const one = signed(answer, '', 'Mo')
    expect(one).toBe('Yes.\n\n-- \nMo\n\nOn Monday, Ada wrote:\n> Will you?')
    expect(signed(one, 'Mo', 'Work')).toBe('Yes.\n\n-- \nWork\n\nOn Monday, Ada wrote:\n> Will you?')
    expect(signed(one, 'Mo', '')).toBe(answer)
  })
  it('offers no time twice, and none that has gone by', () => {
    for (let h = 0; h < 24 * 7; h++) {
      const now = new Date(2026, 11, 28, h).getTime(), all = times(now).map((t) => t.at)
      expect(new Set(all).size).toBe(all.length)
      expect(all.every((t) => t > now)).toBe(true)
    }
  })
})
