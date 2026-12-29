/* What is the same on every screen: nothing made up is shown, notices are said and stay, keys and the keyboard belong
   to one window. */
import { useRef, useState } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { Toasts } from '@/app/App'
import { partMissing } from '@/app/reload'
import { announce, firstSentence } from '@/data/announce'
import { dismissToast, toast, useToasts } from '@/data/toasts'
import { useKeyboardInFront } from '@/desktop/keyboard'
import { usedNow, writeClipboard } from '@/ui/clipboard'
import { isSend, useKeysHere } from '@/ui/keys'
import { byId, pageOpened } from '@/ui/pages'
import { BREAKS, FakeCore, LATER, Refusal, settle } from './fake-core'

beforeEach(() => { new FakeCore(); useToasts.setState({ toasts: [] }) })

describe('before it is known what is behind the window', () => {
  const start = async (how: () => unknown) => {
    vi.resetModules()
    const core = new FakeCore()
    core.reply('GET', /^\/health$/, how)
    core.reply('GET', /^\/settings\/server\.address$/, how)
    const { Known } = await import('@/app/known')
    render(<Known><p>Made up for show</p></Known>)
    await settle(20)
    return core
  }

  it('says that Demido is not answering when only files do, and goes on by itself when a core answers', async () => {
    vi.useFakeTimers()
    try {
      vi.resetModules()
      const core = new FakeCore()
      // A web server with the window's files and no core behind it answers any address with the page.
      core.reply('GET', /^\/health$/, () => '<!doctype html><title>Demido Studio</title>')
      const { Known, NOT_ANSWERING } = await import('@/app/known')
      const { Toasts } = await import('@/app/App')
      render(<><Known><p>The person's own</p></Known><Toasts /></>)
      await act(() => vi.advanceTimersByTimeAsync(20_000))
      expect(screen.getByRole('region', { name: NOT_ANSWERING })).toBeTruthy()
      expect(screen.getAllByRole('status').some((s) => s.textContent?.includes(NOT_ANSWERING))).toBe(true)
      expect(screen.queryByText("The person's own")).toBeNull()
      core.reply('GET', /^\/health$/, () => ({ status: 'ok', version: '0.0.0' }))
      await act(() => vi.advanceTimersByTimeAsync(15_000))
      expect(screen.getByText("The person's own")).toBeTruthy()
      expect(screen.queryByRole('region', { name: NOT_ANSWERING })).toBeNull()
    } finally { vi.useRealTimers() }
  })

  it('shows nothing made up while the core is slow', async () => {
    await start(() => LATER)
    expect(screen.queryByText('Made up for show')).toBeNull()
  })

  it('shows nothing made up when the core breaks off or is busy', async () => {
    await start(() => new Refusal(503, 'busy', 'One moment.'))
    expect(screen.queryByText('Made up for show')).toBeNull()
  })

  it('shows nothing made up when the network fails', async () => {
    await start(() => BREAKS)
    expect(screen.queryByText('Made up for show')).toBeNull()
  })
})

describe('a place in a screen', () => {
  it('is found in a window taken out of Demido, for as long as that is open', () => {
    const out = document.implementation.createHTMLDocument()
    out.body.innerHTML = '<section id="set-looks"></section>'
    expect(byId('set-looks')).toBeNull()
    const gone = pageOpened(out)
    expect(byId('set-looks')?.ownerDocument).toBe(out)
    gone()
    expect(byId('set-looks')).toBeNull()
  })
})

describe('a notice', () => {
  it('of a failure is an alert, and stays until it is closed', async () => {
    render(<Toasts />)
    vi.useFakeTimers()
    try {
      act(() => { toast('Saved.'); toast('Not sent.', undefined, 'task-failed') })
      expect(screen.getByRole('alert').textContent).toContain('Not sent.')
      act(() => { vi.advanceTimersByTime(60_000) })
      expect([...document.querySelectorAll('.d-toast')].map((t) => t.textContent)).toEqual([expect.stringContaining('Not sent.')])
      act(() => { dismissToast(useToasts.getState().toasts[0].id); vi.advanceTimersByTime(1000) })
      expect(screen.queryByRole('alert')).toBeNull()
    } finally { vi.useRealTimers() }
  })

  it('and an answer that is ready are said to a screen reader', async () => {
    render(<Toasts />)
    act(() => announce(`Answer ready. ${firstSentence('## Colours\n**Red** and `blue`. And more.')}`))
    expect(screen.getAllByRole('status').some((s) => s.textContent?.includes('Red and blue.'))).toBe(true)
  })
})

describe('Enter', () => {
  it('sends, but not with Shift nor when it ends a word', () => {
    const enter = { key: 'Enter', shiftKey: false }
    expect([isSend(enter), isSend({ ...enter, shiftKey: true }), isSend({ ...enter, nativeEvent: { isComposing: true } }), isSend({ ...enter, keyCode: 229 }), isSend({ ...enter, key: 'a' })]).toEqual([true, false, false, false, false])
  })
})

describe('a part of the window that does not come', () => {
  const missing = async (how: () => unknown) => {
    const core = new FakeCore()
    core.reply('GET', /^\/$/, how)
    const reload = vi.fn()
    await partMissing(reload)
    return reload
  }

  it('loads the window again when Demido was updated, once, and never while Demido is away', async () => {
    sessionStorage.clear()
    expect(await missing(() => BREAKS)).not.toHaveBeenCalled()
    expect(await missing(() => new Refusal(502, 'gateway', 'Starting.'))).not.toHaveBeenCalled()
    expect(await missing(() => 'a page')).toHaveBeenCalledOnce()
    expect(await missing(() => 'a page')).not.toHaveBeenCalled()
  })
})

/** Two windows of the desktop, with a field in each. */
function Two({ keys }: { keys?: (which: string) => void }) {
  const [front, setFront] = useState('a')
  return <><button onClick={() => setFront(front === 'a' ? 'b' : 'a')}>Other window</button>{['a', 'b'].map((w) => <Win key={w} name={w} front={front === w} keys={keys} />)}</>
}
function Win({ name, front, keys }: { name: string; front: boolean; keys?: (which: string) => void }) {
  const box = useRef<HTMLElement>(null)
  const { onFocus } = useKeyboardInFront(box, front)
  useKeysHere(box, Boolean(keys), (e) => { if (e.key === 'Escape') keys!(name) })
  return <section ref={box} className="win" tabIndex={-1} data-front={front ? '' : undefined} aria-label={name} onFocus={onFocus}><input aria-label={`field ${name}`} /></section>
}

describe('windows', () => {
  it('take the keyboard when they come to the front, where it was last', async () => {
    render(<Two />); await settle(5)
    act(() => screen.getByLabelText('field a').focus())
    fireEvent.click(screen.getByText('Other window')); await settle(5)
    expect(document.activeElement).toBe(screen.getByRole('region', { name: 'b' }))
    fireEvent.click(screen.getByText('Other window')); await settle(5)
    expect(document.activeElement).toBe(screen.getByLabelText('field a'))
  })

  it('leave the box to ask Demido in alone while something is typed there', async () => {
    render(<><textarea data-askbox="" aria-label="ask" /><Two /></>); await settle(5)
    act(() => screen.getByLabelText('ask').focus())
    fireEvent.click(screen.getByText('Other window')); await settle(5)
    expect(document.activeElement).toBe(screen.getByLabelText('ask'))
  })

  it('hear the keys pressed in them, and no others', async () => {
    const keys = vi.fn()
    render(<Two keys={keys} />); await settle(5)
    fireEvent.keyDown(screen.getByLabelText('field b'), { key: 'Escape' })
    expect(keys.mock.calls).toEqual([['b']])
    // With the keyboard nowhere, the one in front.
    fireEvent.keyDown(document.body, { key: 'Escape' })
    expect(keys.mock.calls).toEqual([['b'], ['a']])
  })
})

describe('copying', () => {
  it('uses the clipboard of the window the person is in', async () => {
    const main = vi.fn(async () => {}), out = vi.fn(async () => {})
    Object.assign(navigator, { clipboard: { writeText: main } })
    usedNow({ closed: false, navigator: { clipboard: { writeText: out } } } as unknown as Window)
    await writeClipboard('words')
    expect([main.mock.calls.length, out.mock.calls]).toEqual([0, [['words']]])
    usedNow(window)
    await writeClipboard('words')
    expect(main).toHaveBeenCalledWith('words')
  })
})
