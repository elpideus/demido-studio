/* Characters: the list and the one that is open, talking with it, how it answers changed where it stands, and one made,
   copied, brought in and deleted. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation, useNavigate, type NavigateFunction } from 'react-router'
import { useCharacters, type Character } from '@/data/characters'
import { draftNames } from '@/data/drafts'
import { useLocal } from '@/data/local-models'
import { useProviders } from '@/data/providers'
import { useReal, type CoreSession } from '@/data/real-sessions'
import { useToasts } from '@/data/toasts'
import { useSettings } from '@/data/settings'
import { feature } from '@/features/characters'
import { Begin } from '@/features/characters/begin'
import { TooltipProvider } from '@/ui'
import { FakeCore, Refusal, settle } from './fake-core'

const one = (id: string, name: string, more: Partial<Character> = {}): Character => ({ id, name, about: '', instructions: '', model: null, thinking: null, temperature: null, voice: null, picture: null, greeting: '', starters: [], tools: null, created_at: 1, updated_at: 1, ...more })
const session = (id: string, more: Partial<CoreSession> = {}) => ({ id, title: `Session ${id}`, model: 'small', thinking: 'off', created_at: 1, updated_at: 1, messages: 1, ...more }) as CoreSession
/** What the core is told of a character: all of it but its id, its picture and its dates. */
const told = ({ id: _, picture: __, created_at: ___, updated_at: ____, ...c }: Character) => c

let core: FakeCore, all: Character[]
beforeEach(() => {
  core = new FakeCore()
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(1400)
  useToasts.setState({ toasts: [] })
  useCharacters.setState({ list: null, error: null })
  useProviders.setState({ providers: [] })
  useLocal.setState({ list: { models: [{ id: 'small', state: 'loaded', thinking: ['on'] }] } as never })
  useReal.setState({ list: [session('1', { character_id: 't', updated_at: 5 }), session('2', { character_id: 't', updated_at: 9 }), session('3')] })
  all = [one('g', 'Gardener', { about: 'Knows the soil' }), one('t', 'Tutor', { about: 'Corrects gently', instructions: 'Correct me.', temperature: 0.5 })]
  core.reply('GET', /^\/characters$/, () => all)
  core.reply('GET', /^\/voice$/, () => ({ ready: true, missing_bytes: 0, whisper: false, whisper_bytes: 1, voices: [{ id: '2181', present: true }, { id: '9', present: true }], downloading: null, problem: null, folder: '/v' }))
  core.reply('GET', /^\/sessions/, () => [])
  core.reply('PUT', /^\/characters\/[^/]+$/, (body, path) => { const id = path.split('/')[2]; all = all.map((c) => (c.id === id ? { ...c, ...(body as object) } : c)); return all.find((c) => c.id === id) })
  core.reply('PUT', /\/picture$/, () => all[0])
  core.reply('POST', /^\/characters$/, (body) => { const made = one('n', '', body as Partial<Character>); all = [...all, made]; return made })
})

let at: ReturnType<typeof useLocation>, to: NavigateFunction
function Where() { at = useLocation(); to = useNavigate(); return null }
async function show(path = '/characters') {
  render(<TooltipProvider><MemoryRouter initialEntries={[path]}><Where /><Routes><Route path="/characters/*" element={<feature.Page />} /><Route path="*" element={null} /></Routes></MemoryRouter></TooltipProvider>)
  await settle(20)
}
const title = () => screen.getByRole('heading', { level: 1 }).textContent
const names = () => [...document.querySelectorAll<HTMLElement>('.scr__side .d-row[data-item]')].map((i) => i.dataset.item)
const press = async (name: string | RegExp, inside: HTMLElement = document.body) => { fireEvent.click(within(inside).getAllByRole('button', { name })[0]!); await settle(20) }
const dialog = () => screen.getByRole('dialog')
const pick = async (what: string, of: string) => { fireEvent.contextMenu(document.querySelector(`.scr__side [data-item="${of}"]`)!); await settle(20); fireEvent.click(screen.getByRole('menuitem', { name: what })); await settle(20) }
const write = (label: string | RegExp, value: string) => fireEvent.change(within(dialog()).getByLabelText(label), { target: { value } })

describe('the Characters screen', () => {
  it('shows the one its address asks for, and finds each by name and by what it is for', async () => {
    await show('/characters/t')
    expect([names(), title()]).toEqual([['Gardener', 'Tutor'], 'Tutor'])
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: 'soil' } })
    expect(names()).toEqual(['Gardener'])
    await act(async () => { await to('/characters/t', { state: { asked: 2 } }) })
    expect([names(), title()]).toEqual([['Gardener', 'Tutor'], 'Tutor'])
  })
  it('says so when the one asked for is gone', async () => {
    await show('/characters/none')
    expect(screen.getByText('This character is not here now')).toBeTruthy()
  })
  it('is talked with in a session of its own, or aloud', async () => {
    core.reply('POST', /^\/sessions$/, () => session('new'))
    await show('/characters/t')
    await press('Talk with it')
    expect(core.last('POST', /^\/sessions$/).body).toEqual({ character: 't' })
    expect(at.pathname).toBe('/sessions/new')
    await act(async () => { await to('/characters/t') })
    await press('Talk aloud')
    expect(at.pathname + at.search).toBe('/voice/talk?character=t')
  })
  it('has the sessions with it, the last used first', async () => {
    await show('/characters/t')
    expect([...document.querySelectorAll<HTMLElement>('.chr-talks [data-item]')].map((r) => r.dataset.item)).toEqual(['Session 2', 'Session 1'])
  })
  it('keeps how it answers as it is changed, once the hand rests, with all the rest of it', async () => {
    await show('/characters/t')
    const slider = screen.getByRole('slider', { name: 'Temperature' })
    fireEvent.change(slider, { target: { value: '0.9' } }); fireEvent.change(slider, { target: { value: '1.2' } })
    expect(core.all('PUT', /./)).toHaveLength(0)
    await settle(420)
    expect(core.all('PUT', /./).map((a) => a.body)).toEqual([{ ...told(one('t', 'Tutor', { about: 'Corrects gently', instructions: 'Correct me.' })), temperature: 1.2 }])
  })
  it('keeps a change also when the page is left before the hand rests', async () => {
    await show('/characters/t')
    fireEvent.click(screen.getByRole('switch', { name: 'A temperature of its own' }))
    cleanup(); await settle(20)
    expect(core.last('PUT', /\/t$/).body).toMatchObject({ name: 'Tutor', temperature: null })
  })
  it('puts back what the core refused, and says why', async () => {
    core.reply('PUT', /\/t$/, () => new Refusal(422, 'invalid', 'A temperature is from 0 to 2.'))
    await show('/characters/t')
    fireEvent.change(screen.getByRole('slider', { name: 'Temperature' }), { target: { value: '2' } })
    await settle(420)
    expect(screen.getByRole<HTMLInputElement>('slider', { name: 'Temperature' }).value).toBe('0.5')
    expect(useToasts.getState().toasts[0]!.text).toContain('A temperature is from 0 to 2.')
  })
  it('says that its model is gone, by its name', async () => {
    useProviders.setState({ providers: [{ id: 'anthropic', name: 'Anthropic', accounts: [], chosen: [] }] as never })
    all[1] = { ...all[1]!, model: 'anthropic/claude-sonnet-5-6' }
    await show('/characters/t')
    expect(screen.getByText('It is not here any more. Choose another.')).toBeTruthy()
    expect(document.querySelector('.scr')!.textContent).toContain('Claude Sonnet 5.6')
    expect(document.querySelector('.scr')!.textContent).not.toContain('claude-sonnet-5-6')
  })
  it('keeps what is typed of a new one until it is made, and drops it when asked to', async () => {
    await show()
    await press('New character')
    write('Name', 'Mira')
    fireEvent.keyDown(dialog(), { key: 'Escape' }); await settle(20)
    await press('New character')
    expect(within(dialog()).getByLabelText<HTMLInputElement>('Name').value).toBe('Mira')
    expect(dialog().textContent).toContain('what you had typed before')
    await press('Cancel', dialog())
    expect(draftNames('character/')).toEqual([])
  })
  it('greets, and says what a session with it can begin with', async () => {
    await show('/characters/t')
    await press('Change…')
    write(/^How it greets you/, 'Shall we begin?')
    write('Beginning 1', 'Test my verbs')
    write('Beginning 2', 'Correct this letter')
    await press('Save', dialog())
    expect(core.last('PUT', /\/t$/).body).toMatchObject({ name: 'Tutor', greeting: 'Shall we begin?', starters: ['Test my verbs', 'Correct this letter'], tools: null })
    expect(document.querySelector('.chr-first')!.textContent).toBe('Shall we begin?Test my verbsCorrect this letter')
  })
  it('is given only the tools chosen for it, and all of them again', async () => {
    useSettings.setState((s) => ({ core: { ...s.core, 'web.use': { value: false } as never } }))
    await show('/characters/t')
    const every = screen.getByRole('switch', { name: 'Every tool your settings allow' })
    fireEvent.click(every); await settle(20)
    const kinds = within(screen.getByRole('list', { name: 'Kinds of tools it may use' }))
    expect(kinds.getAllByRole('switch')).toHaveLength(14)
    expect(kinds.getByRole('button', { name: 'The internet: off for all. See it in Tools' })).toBeTruthy()
    fireEvent.click(kinds.getByRole('switch', { name: 'Your mail' })); await settle(420)
    const sent = core.last('PUT', /\/t$/).body as { tools: string[] }
    expect([sent.tools.length, sent.tools.includes('mail'), sent.tools.includes('added')]).toEqual([13, false, true])
    fireEvent.click(screen.getByRole('switch', { name: 'Every tool your settings allow' })); await settle(420)
    expect(core.last('PUT', /\/t$/).body).toMatchObject({ tools: null })
  })
  it('begins a session at the press of one of its beginnings', async () => {
    core.reply('POST', /^\/sessions\/s1\/messages$/, () => ({ said: { id: 'm1' }, answer: { id: 'm2' } }))
    render(<TooltipProvider><Begin session="s1" character={one('t', 'Tutor', { greeting: 'Shall we begin?', starters: ['Test my verbs'] })} /></TooltipProvider>)
    expect(screen.getByText('Shall we begin?')).toBeTruthy()
    await press('Test my verbs')
    expect(core.last('POST', /messages$/).body).toMatchObject({ content: 'Test my verbs', plan: false })
  })
  it('makes a new one and opens it', async () => {
    await show()
    await press('New character')
    write('Name', 'Mira'); write(/What it is told/, 'Be brief.')
    await press('Make it', dialog())
    expect(core.last('POST', /^\/characters$/).body).toMatchObject({ name: 'Mira', instructions: 'Be brief.', model: null, temperature: null })
    expect([at.pathname, title()]).toEqual(['/characters/n', 'Mira'])
  })
  it('changes its words, and leaves how it answers as it is by then', async () => {
    await show('/characters/t')
    await pick('Change…', 'Tutor')
    write(/What it is told/, 'Correct me kindly.')
    act(() => useCharacters.setState({ list: all.map((c) => (c.id === 't' ? { ...c, temperature: 1.5 } : c)) }))
    await press('Save', dialog())
    expect(core.last('PUT', /\/t$/).body).toMatchObject({ instructions: 'Correct me kindly.', temperature: 1.5 })
  })
  it('copies one with its picture', async () => {
    all[1] = { ...all[1]!, picture: 'image/png' }
    await show('/characters/t')
    core.reply('GET', /\/t\/picture/, () => 'picture')
    await pick('Make a copy…', 'Tutor')
    await press('Make it', dialog())
    expect(core.last('POST', /^\/characters$/).body).toMatchObject({ name: 'Tutor (copy)', instructions: 'Correct me.', temperature: 0.5 })
    expect(core.all('PUT', /^\/characters\/n\/picture$/)).toHaveLength(1)
  })
  it('makes one only once when its picture is refused the first time', async () => {
    let refuses = true
    core.reply('PUT', /\/n\/picture$/, () => (refuses ? new Refusal(422, 'invalid', 'A picture is 5 MB at most.') : all[0]))
    await show()
    await press('New character')
    write('Name', 'Mira')
    vi.stubGlobal('URL', Object.assign(URL, { createObjectURL: () => 'blob:x', revokeObjectURL: () => {} }))
    fireEvent.change(dialog().querySelector('input[type=file]')!, { target: { files: [new File(['x'], 'x.png', { type: 'image/png' })] } })
    await press('Make it', dialog())
    expect(dialog().textContent).toContain('5 MB at most')
    refuses = false
    await press('Make it', dialog())
    expect(core.all('POST', /^\/characters$/)).toHaveLength(1)
    expect(title()).toBe('Mira')
  })
  it('brings several in, opens the last, and names the one that could not be', async () => {
    core.reply('POST', /^\/characters\/import$/, (body) => {
      const name = (body as File).name
      if (name === 'bad.json') return new Refusal(422, 'invalid', 'This is not a character card.')
      const character = one(name, name); all = [...all, character]
      return { character, notes: ['Its model is not here.'] }
    })
    await show()
    const files = ['a.png', 'b.png', 'bad.json'].map((n) => new File(['x'], n))
    fireEvent.change(document.querySelector('.scr__side input[type=file]')!, { target: { files } }); await settle(40)
    expect([at.pathname, names().length]).toEqual(['/characters/b.png', 4])
    const said = useToasts.getState().toasts.map((t) => t.text).join('\n')
    expect(said).toContain('b.png is brought in. Its model is not here.')
    expect(said).toContain('bad.json was not brought in. This is not a character card.')
  })
  it('deletes only after a yes', async () => {
    core.reply('DELETE', /^\/characters\/t$/, () => { all = all.filter((c) => c.id !== 't'); return true })
    await show('/characters/t')
    await pick('Delete…', 'Tutor')
    expect(core.all('DELETE', /./)).toHaveLength(0)
    await press('Delete', dialog())
    expect([at.pathname, names(), title()]).toEqual(['/characters', ['Gardener'], 'Gardener'])
  })
  it('says what belongs here when there is none', async () => {
    all = []
    await show()
    expect(screen.getByText('Someone to talk with')).toBeTruthy()
  })
})
