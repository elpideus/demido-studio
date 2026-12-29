/* A vault that is not kept in step: why is shown, and nothing is deleted without the person's yes to what they saw. */
import { beforeEach, describe, expect, it } from 'vitest'
import { fireEvent, render, screen } from '@testing-library/react'
import type { Held, Place } from '@/data/places'
import { useToasts } from '@/data/toasts'
import { InStep } from '@/features/files/in-step'
import { FakeCore, Refusal, settle } from './fake-core'

let core: FakeCore
const held = (more: Partial<Held>): Held => ({ why: 'many', side: 'there', message: '30 files are gone from /obsidian.', deletes_here: 30, deletes_there: 0, some: ['a.md', 'b.md'], go_on: 'as-shown', ...more })
const vault = (h: Held | null, left: { path: string; why: string }[] = []): Place => ({ id: 'v', kind: 'vault', name: 'Notes', path: '/v', own: true, keep_in_step: '/obsidian', obsidian: false, missing: false, created_at: 1, in_step: { held: h, left, left_in_all: left.length, at: 1 } })
const steps = () => core.all('POST', /^\/places\/v\/step/).map((a) => a.path)

beforeEach(() => {
  core = new FakeCore()
  useToasts.setState({ toasts: [] })
  core.reply('GET', /^\/places$/, () => ({ places: [], home: null }))
  core.reply('POST', /^\/places\/v\/step/, () => ({ came: [], went: [], deleted_here: [], deleted_there: [], conflicts: [], left: [] }))
})

describe('a vault that is not kept in step', () => {
  it('says why, and deletes only after the person saw which files and said yes', async () => {
    render(<InStep place={vault(held({}))} />)
    expect(screen.getByRole('note').textContent).toContain('30 files are gone from /obsidian.')
    fireEvent.click(screen.getByRole('button', { name: 'Go on…' })); await settle(20)
    expect(steps()).toEqual([])
    expect(screen.getByText('a.md')).toBeTruthy()
    expect(screen.getByText('and 28 more')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: 'Delete 30 files' })); await settle(20)
    expect(steps()).toEqual(['/places/v/step?go_on=as-shown'])
  })

  it('says that nothing was deleted when more is gone by now', async () => {
    core.reply('POST', /^\/places\/v\/step/, () => new Refusal(409, 'busy', '31 files are gone.'))
    render(<InStep place={vault(held({}))} />)
    fireEvent.click(screen.getByRole('button', { name: 'Go on…' })); await settle(20)
    fireEvent.click(screen.getByRole('button', { name: 'Delete 30 files' })); await settle(20)
    expect(useToasts.getState().toasts.map((t) => t.text)).toEqual(['Nothing was deleted: more changed meanwhile. Look at it again.'])
    expect(screen.queryByText('a.md')).toBeNull()
  })

  it('is one line in a narrow list, that opens the rest', async () => {
    const { rerender } = render(<InStep brief place={vault(held({}))} />)
    expect(screen.queryByRole('button', { name: 'Go on…' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: /Not kept in step now/ })); await settle(20)
    fireEvent.click(screen.getByRole('button', { name: 'Go on…' })); await settle(20)
    expect(screen.getByText('a.md')).toBeTruthy()
    // Right again by itself meanwhile, and held another time: nothing opens unasked.
    rerender(<InStep brief place={{ ...vault(held({})), in_step: { held: null, left: [], left_in_all: 0, at: 1 } }} />)
    rerender(<InStep brief place={vault(held({}))} />); await settle(20)
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('offers no yes for a folder that is away', () => {
    render(<InStep place={vault(held({ why: 'missing', deletes_here: 0, some: [], go_on: null }))} />)
    expect(screen.queryByRole('button', { name: /Go on/ })).toBeNull()
    expect(screen.getByRole('button', { name: 'Look again' })).toBeTruthy()
  })

  it('lists what could not be kept in step, and is not there when all is well', () => {
    const { rerender, container } = render(<InStep place={vault(null, [{ path: 'locked.md', why: 'your user may not read it' }])} />)
    expect(screen.getByText('1 file could not be kept in step')).toBeTruthy()
    rerender(<InStep place={vault(null)} />)
    expect(container.textContent).toBe('')
  })
})
