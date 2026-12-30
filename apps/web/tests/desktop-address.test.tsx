/* What an address opens when Demido starts: the windows kept from before are there again, and what was asked for is in
   front of them. */
import { beforeEach, expect, it } from 'vitest'
import { act, render } from '@testing-library/react'
import { Desktop } from '@/desktop/Desktop'
import { useDesk, type Win } from '@/desktop/store'
import { FakeCore, settle } from './fake-core'

const kept = (id: string, path: string, z: number): Win => ({ id, app: path.split('/')[1]!, path, x: 40, y: 40, w: 700, h: 500, minimized: false, snap: null, restore: null, pinned: false, z, out: null })
let core: FakeCore

beforeEach(() => {
  core = new FakeCore()
  core.reply('GET', /^\/desktop\//, () => ({ layout: { version: 1, area: { w: 1200, h: 800 }, wins: [kept('a', '/sessions', 2), kept('b', '/files', 1)] } }))
  useDesk.setState({ wins: [], ready: false })
})

const front = () => [...useDesk.getState().wins].sort((a, b) => b.z - a.z)[0]?.path
const start = async (address: string, meanwhile?: () => void) => {
  history.replaceState(null, '', address)
  const shown = render(<Desktop />)
  meanwhile?.()
  await act(() => settle(30))
  return shown
}

it('opens what the address asks for, over the windows kept from before', async () => {
  await start('#/schedules')
  expect(front()).toBe('/schedules')
  expect(useDesk.getState().wins.map((w) => w.path).sort()).toEqual(['/files', '/schedules', '/sessions'])
  expect(window.location.hash).toBe('#/schedules')
  expect(document.title).toBe('Schedules · Demido Studio')
})

it('brings the window forward that is open there already, and leaves the rest as it was without an address', async () => {
  const shown = await start('#/files')
  expect([front(), useDesk.getState().wins.length]).toEqual(['/files', 2])
  shown.unmount()
  useDesk.setState({ wins: [], ready: false })
  await start('#/')
  expect([front(), useDesk.getState().wins.length]).toEqual(['/sessions', 2])
})

it('follows an address that comes while the windows are still being read', async () => {
  await start('#/', () => { history.replaceState(null, '', '#/vault'); window.dispatchEvent(new HashChangeEvent('hashchange')) })
  expect(front()).toBe('/vault')
  expect(useDesk.getState().wins).toHaveLength(3)
})

it('calls the window of an app what the person calls the app, from the moment they do', async () => {
  const { useApps } = await import('@/data/apps')
  const list = (name: string) => useApps.setState({ list: [{ id: 'tally', name, icon: 'leaf', in_dock: true, granted: [], version: 1 } as never] })
  const { container } = await start('#/apps/tally', () => list('Tally'))
  act(() => list('My count'))
  expect(container.querySelector('.win[data-front] .win__title')?.textContent).toBe('My count')
  expect(document.title).toBe('My count · Demido Studio')
})
