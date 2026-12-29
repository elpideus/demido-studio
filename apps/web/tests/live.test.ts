/* An answer put together from its pieces (src/data/live.ts), with a core that says where each belongs and with one that
   does not. */
import { describe, expect, it, vi } from 'vitest'
import { holdsUp, phaseOf, phaseSaid } from '@/data/phase'
import { LiveText, type Writing } from '@/data/live'
import type { SessionDetail } from '@/data/real-sessions'

const detail = (writing: unknown) => ({ session: { id: 's' }, writing }) as unknown as SessionDetail

describe('an answer as it is written', () => {
  it('grows with each piece from a core that says nothing of places', () => {
    const live = new LiveText(() => {})
    let have: Writing | undefined
    for (const text of ['One', ', two', ', three']) have = live.add(have, 'm', 's', { text })
    expect(have?.text).toBe('One, two, three')
  })

  it('has each word once when a piece comes twice, or overlaps', () => {
    const live = new LiveText(() => {})
    let have = live.add(undefined, 'm', 's', { text: 'Red 🎨, blue', text_at: 0 })
    have = live.add(have, 'm', 's', { text: 'blue and', text_at: 'Red 🎨, '.length })
    expect(have.text).toBe('Red 🎨, blue and')
  })

  it('asks for what is missing, and has it whole afterwards', () => {
    const gap = vi.fn()
    const live = new LiveText(gap)
    let have = live.add(undefined, 'm', 's', { text: 'One', text_at: 0 })
    have = live.add(have, 'm', 's', { text: ' three', text_at: 7 })
    expect(have.text).toBe('One')
    expect(gap).toHaveBeenCalledWith('s')
    have = live.add(have, 'm', 's', { text: ' four', text_at: 13 })
    expect(live.read(() => have, detail({ message: 'm', text: 'One two', thought: '' }))?.writing.text).toBe('One two three four')
  })

  it('lets go of what was written when the model begins its answer again', () => {
    const live = new LiveText(() => {})
    let have = live.add(undefined, 'm', 's', { text: 'A first try, and a long one', text_at: 0, thought: 'First thought', thought_at: 0 })
    have = live.add(have, 'm', 's', { text: '', text_at: 0, thought: 'Again', thought_at: 0 })
    expect(have).toEqual({ text: '', thought: 'Again' })
    // Also when the new answer begins with the same words as the first.
    have = live.add({ text: 'A first try, and a long one', thought: '' }, 'm', 's', { text: 'A first', text_at: 0 })
    have = live.add(have, 'm', 's', { text: ' answer', text_at: 7 })
    expect(have.text).toBe('A first answer')
  })

  it('takes the session as it was read for the truth when the answer was begun again meanwhile', () => {
    const live = new LiveText(() => {})
    const old = { text: 'A first try, and a long one', thought: '' }
    expect(live.read(() => old, detail({ message: 'm', text: 'The sec', thought: '' }))?.writing.text).toBe('The sec')
    // What is only further on than the reading stays.
    expect(live.read(() => old, detail({ message: 'm', text: 'A first', thought: '' }))?.writing.text).toBe(old.text)
  })

  it('starts with the text so far when it is opened in the middle', () => {
    const live = new LiveText(() => {})
    const read = live.read(() => undefined, detail({ message: 'm', text: 'So far', thought: 'hm' }))
    expect(read?.writing).toEqual({ text: 'So far', thought: 'hm' })
    expect(live.read(() => undefined, detail(null))).toBeNull()
  })
})

describe('what an answer is doing before it is there', () => {
  it('is said in a few words, with the core\'s own where it has them', () => {
    expect(phaseSaid(phaseOf({ phase: 'loading', note: null })!, 'Qwen3 4B')).toBe('Loading Qwen3 4B')
    expect(phaseSaid(phaseOf({ phase: 'retrying', note: 'Anthropic is too busy right now. Demido asks again in 5 seconds (try 1 of 3).' })!, 'Haiku')).toContain('asks again in 5 seconds')
    expect(holdsUp(phaseOf({ phase: 'retrying' }))).toBe(true)
    expect(holdsUp(phaseOf({ phase: 'writing' }))).toBe(false)
  })

  it('is nothing for a core that does not tell, or tells something this window does not know', () => {
    expect(phaseOf(undefined)).toBeNull()
    expect(phaseOf({ phase: 'dreaming' })).toBeNull()
  })
})
