import { fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { isServers, useOutside, watchLinks } from '@/data/outside'
import { OutsideQuestion } from '@/features/browser/outside'

const opened = vi.fn()
let off = () => {}
beforeEach(() => { opened.mockReset(); vi.stubGlobal('open', opened); off = watchLinks(document) })
afterEach(() => { off(); vi.unstubAllGlobals(); useOutside.setState({ asked: null }) })

test('a server of a model is known by its name, and nothing else is taken for one', () => {
  expect(isServers('http://s1-1a2b3c4d.localhost:4173/a')).toBe(true)
  for (const other of ['http://localhost:4173/', 'https://s1-1a2b3c4d.localhost.example.org/', 'https://example.org/', 'about:blank', '', 'not one']) expect(isServers(other)).toBe(false)
})

test('a link to its page is held back wherever it is, asked about once, and any other link is let be', async () => {
  const followed = vi.fn((e: MouseEvent) => { e.preventDefault() })
  render(<MemoryRouter><a href="http://s2-1a2b3c4d.localhost:4173/">my page</a><a href="https://example.org/" onClick={(e) => followed(e.nativeEvent)}>elsewhere</a><OutsideQuestion /></MemoryRouter>)
  fireEvent.click(screen.getByText('elsewhere'))
  expect(followed).toHaveBeenCalledTimes(1)
  expect(useOutside.getState().asked).toBeNull()

  const link = screen.getByText('my page')
  expect(fireEvent.click(link)).toBe(false)
  expect(opened).not.toHaveBeenCalled()
  fireEvent.click(await screen.findByText('In my own browser'))
  expect(opened).toHaveBeenCalledWith('http://s2-1a2b3c4d.localhost:4173/', '_blank', 'noopener,noreferrer')
  expect(fireEvent(link, new MouseEvent('auxclick', { button: 1, bubbles: true, cancelable: true }))).toBe(false)
  expect(opened).toHaveBeenCalledTimes(2)
})
