/* What models changed in Demido's window: newest first, each undone, used again or forgotten on its own. */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router'
import { piecesOf } from '@/features/changes/diff'
import { FakeCore, Refusal, settle } from './fake-core'

let core: FakeCore
beforeEach(() => { core = new FakeCore(); localStorage.clear(); vi.resetModules() })

describe('the lines of a change', () => {
  it('are told apart by their place: one taken away that begins with dashes is not a file’s name', () => {
    const [look, made] = piecesOf(['--- a/src/look.css', '+++ b/src/look.css', '@@ -1,3 +1,3 @@', ' .home {', '---d-space: 1px;', '+--d-space: 2px;', ' }', '--- /dev/null', '+++ b/src/new.ts', '@@ -0,0 +1 @@', '+++ counted', '\\ No newline at end of file', ''].join('\n'))
    expect(look.path).toBe('src/look.css')
    expect(look.parts[0].map((l) => [l.kind, l.text, l.was, l.now])).toEqual([['same', '.home {', 1, 1], ['take', '--d-space: 1px;', 2, undefined], ['add', '--d-space: 2px;', undefined, 2], ['same', '}', 3, 3]])
    expect([made.path, made.made]).toEqual(['src/new.ts', true])
    expect(made.parts[0].map((l) => [l.kind, l.text])).toEqual([['add', '++ counted'], ['note', 'No newline at end of file']])
  })
  it('are nothing for nothing', () => { expect(piecesOf('')).toEqual([]) })
})

const NONE = { verdict: '', summary: '', findings: [], demido: [], model: null }
const CHANGE = (n: number, said: string, state: string, more: object = {}) => ({ n, said, summary: '', by: 'a-model', session: 's1', made_at: Date.now() - (10 - n) * 1000, changed_at: 1, state, why: null, review: NONE, files: [{ path: 'src/look.css', added: 1, removed: 1, new: false }], carried: false, making: false, ...more })
let list: { on: boolean; can: boolean; build: string | null; changes: ReturnType<typeof CHANGE>[] }

async function show() {
  core.reply('GET', /^\/window\/changes$/, () => list)
  core.reply('GET', /diff$/, () => ({ diff: '--- a/src/look.css\n+++ b/src/look.css\n@@ -1 +1 @@\n-small\n+large\n' }))
  const [{ feature }, { TooltipProvider }] = await Promise.all([import('@/features/changes'), import('@/ui')])
  render(<TooltipProvider><MemoryRouter initialEntries={['/changes']}><Routes><Route path="/changes/*" element={<feature.Page />} /></Routes></MemoryRouter></TooltipProvider>)
  await settle(20)
}
const press = async (el: HTMLElement) => { act(() => { fireEvent.click(el) }); await settle(20) }
const rows = () => [...document.querySelectorAll<HTMLElement>('.scr__side .d-row')].map((r) => r.dataset.item)
const choose = (said: string) => press([...document.querySelectorAll<HTMLElement>('.scr__side .d-row')].find((r) => r.dataset.item!.startsWith(said))!)
const page = () => within(document.querySelector<HTMLElement>('.scr__main')!)

describe('the Changes screen', () => {
  beforeEach(() => { list = { on: true, can: true, build: 'x', changes: [CHANGE(4, 'Round corners', 'on'), CHANGE(3, 'Bigger icons', 'off'), CHANGE(2, 'Clock in the middle', 'failed', { why: 'It broke.' }), CHANGE(1, 'Less air', 'off', { why: 'You said no.' })] } })

  it('lists them newest first, each with how it stands', async () => {
    await show()
    expect(rows()).toEqual(['Round corners, In use', 'Bigger icons, Undone', 'Clock in the middle, Broke, put back', 'Less air, Not used'])
  })

  it('undoes one, and brings one back', async () => {
    core.reply('POST', /^\/window\/changes\//, () => ({}))
    await show()
    await choose('Round corners')
    expect(page().getByText('large')).toBeTruthy()
    await press(page().getByRole('button', { name: 'Undo' }))
    expect(core.last('POST', /./).path).toBe('/window/changes/4/undo')
    await choose('Bigger icons')
    await press(page().getByRole('button', { name: 'Use it again' }))
    expect(core.last('POST', /./).path).toBe('/window/changes/3/again')
  })

  it('says why one could not be undone, in the core’s words', async () => {
    core.reply('POST', /undo$/, () => new Refusal(400, 'invalid', 'A later change was made on top of this one. Undo that one first.'))
    await show(); await choose('Round corners')
    await press(page().getByRole('button', { name: 'Undo' }))
    const { useToasts } = await import('@/data/toasts')
    expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['A later change was made on top of this one. Undo that one first.'])
  })

  it('does not say that a change is in use while all are off', async () => {
    list.on = false
    core.reply('PUT', /^\/window\/use$/, () => list)
    await show()
    expect(rows()[0]).toBe('Round corners, Off with all changes')
    await choose('Round corners')
    await press(page().getByRole('button', { name: 'Use the changes' }))
    expect(core.last('PUT', /use$/).body).toEqual({ on: true })
  })

  it('warns before one is used in which something serious was found', async () => {
    list.changes[1] = CHANGE(3, 'Bigger icons', 'off', { review: { ...NONE, demido: [{ what: 'It hides how Demido asks you.', rule: '.ask', serious: true }] } })
    await show(); await choose('Bigger icons')
    expect(page().getByText(/Something serious was found in it/)).toBeTruthy()
  })

  it('asks before a change is forgotten', async () => {
    core.reply('DELETE', /./, () => { list = { ...list, changes: list.changes.filter((c) => c.n !== 3) }; return null })
    await show(); await choose('Bigger icons')
    await press(page().getByRole('button', { name: /Bigger icons/ }))
    await press(await screen.findByRole('menuitem', { name: 'Forget it…' }))
    expect(core.all('DELETE', /./)).toHaveLength(0)
    await press(screen.getByRole('button', { name: 'Forget it' }))
    expect(core.last('DELETE', /./).path).toBe('/window/changes/3')
    // Its page is gone, and the keyboard goes on in the list.
    await settle(200)
    expect(rows()).toHaveLength(3)
    expect(document.activeElement?.closest('.scr__side')).toBeTruthy()
  })

  it('finds by words and by how they stand', async () => {
    await show()
    const box = screen.getByLabelText('Search changes')
    fireEvent.change(box, { target: { value: 'clock' } }); await settle(5)
    expect(rows()).toEqual(['Clock in the middle, Broke, put back'])
    fireEvent.change(box, { target: { value: 'nowhere' } }); await settle(5)
    await press(screen.getByRole('button', { name: 'Show all changes' }))
    expect(rows()).toHaveLength(4)
  })
})
