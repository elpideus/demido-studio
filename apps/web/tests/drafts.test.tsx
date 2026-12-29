/* What a person typed is kept until it is sent (src/data/drafts.ts). */
import { describe, expect, it, vi } from 'vitest'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { back, draftOf, dropDraft, setDraft, useDraft, whenFull } from '@/data/drafts'

function Box({ of }: { of: string }) {
  const [text, setText] = useDraft(of, '')
  return <textarea aria-label="Box" value={text} onChange={(e) => setText(e.target.value)} />
}
const box = () => screen.getByLabelText<HTMLTextAreaElement>('Box')

describe('drafts', () => {
  it('belong to what they are for, and are there again when it is', () => {
    const { rerender } = render(<Box of="t1/a" />)
    fireEvent.change(box(), { target: { value: 'half a question' } })
    rerender(<Box of="t1/b" />)
    expect(box().value).toBe('')
    fireEvent.change(box(), { target: { value: 'another' } })
    rerender(<Box of="t1/a" />)
    expect(box().value).toBe('half a question')
  })

  it('are there after the page was read again', async () => {
    setDraft('t2', '', 'kept')
    window.dispatchEvent(new Event('pagehide'))
    vi.resetModules()
    const again = await import('@/data/drafts')
    expect(again.draftOf('t2', '')).toBe('kept')
  })

  it('are gone at once when they were sent', async () => {
    setDraft('t3', '', 'sent')
    dropDraft('t3')
    vi.resetModules()
    expect((await import('@/data/drafts')).draftOf('t3', '')).toBe('')
  })

  it('stay in the box when the browser has no room for them, and that is said once', () => {
    const said = vi.fn()
    whenFull(said)
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new DOMException('full', 'QuotaExceededError') })
    setDraft('t5', '', 'a')
    window.dispatchEvent(new Event('pagehide'))
    setDraft('t5', '', 'ab')
    window.dispatchEvent(new Event('pagehide'))
    expect(draftOf('t5', '')).toBe('ab')
    expect(said).toHaveBeenCalledOnce()
  })

  it('that could not be sent come back before what was typed since', () => {
    setDraft('t4', '', 'typed since')
    act(() => setDraft('t4', '', (since) => back('not sent', since)))
    expect(draftOf('t4', '')).toBe('not sent\n\ntyped since')
  })
})
