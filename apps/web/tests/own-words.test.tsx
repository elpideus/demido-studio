/* What Demido puts round a person's words is never shown as theirs, and a long list always shows what is open. */
import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { ownWords, parted } from '@/data/own-words'
import { Some } from '@/ui/list'

describe('the person’s own words', () => {
  const all: [string, string][] = [
    ['When is it due?\n\n(This is about an email in my mail. It is message 1.)', 'When is it due?'],
    ['Make this wider.\n\n(I pointed at this part of Demido\'s window: a button. Change it.)', 'Make this wider.'],
    ['A timer\n\n(This is about a new app in Demido: make it.)', 'A timer'],
    ['(Demido\'s note: this came through Telegram.)\n\nWhat is new?', 'What is new?'],
    ['(Demido\'s note: this came through Telegram.)\n\nWhat is it?\n\n(This is about a file of mine.)', 'What is it?'],
    ['Look.\n\n(Demido\'s note: a picture came with this, and did not come through.)', 'Look.'],
    ['Nothing (of this) is added.\n\n(Not this either.)', 'Nothing (of this) is added.\n\n(Not this either.)'],
    ['', ''],
  ]
  it.each(all)('of %j are %j', (message, own) => {
    expect(ownWords(message)).toBe(own)
    const p = parted(message)
    expect(p.before + p.own + p.after).toBe(message)
  })
})

describe('a long list', () => {
  const of = Array.from({ length: 500 }, (_, i) => i)
  it('draws the open one, however far down it stands', () => {
    const list = (open?: number) => <Some of={of} open={open === undefined ? undefined : (n) => n === open}>{(n) => <p key={n}>row {n}</p>}</Some>
    const { rerender } = render(list())
    expect(screen.queryByText('row 340')).toBeNull()
    rerender(list(340))
    expect(screen.getByText('row 340')).toBeTruthy()
    // Going back to an early one takes nothing away.
    rerender(list(2))
    expect(screen.getByText('row 340')).toBeTruthy()
  })
})
