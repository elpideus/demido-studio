/* The dock's pins and pages, the launcher's search, and the tone of words on a wallpaper (DECISIONS I28, I29). */
import { describe, expect, it } from 'vitest'
import { pagesOf, pinned, placed } from '@/desktop/pins'
import { answers } from '@/data/find'
import { OTHER_WORDS } from '@/features/settings/words'
import { luminance } from '@/desktop/tone'

const all = [
  { key: 'sessions', app: 'sessions' }, { key: 'files', app: 'files' }, { key: 'tools', app: 'tools' },
  { key: 'messages/whatsapp', app: 'messages' }, { key: 'apps/counter', app: 'apps', dock: true }, { key: 'apps/quiet', app: 'apps', dock: false }, { key: 'settings', app: 'settings' },
]

describe('what is pinned', () => {
  it('is what Demido has, until the person changed something', () => {
    expect(pinned(all, '')).toEqual(['sessions', 'files', 'messages/whatsapp', 'apps/counter', 'settings'])
    expect(pinned(all, undefined)).toEqual(pinned(all, '  '))
  })
  it("is the person's list in their order, once each, without what is no longer there", () => {
    expect(pinned(all, 'settings, tools,settings,gone')).toEqual(['settings', 'tools', 'apps/counter'])
  })
  it('can be nothing at all', () => {
    expect(pinned(all.filter((e) => !e.key.startsWith('apps/')), 'none')).toEqual([])
  })
  it('puts one at its place, whether it was there or not', () => {
    expect(placed(['a', 'b', 'c'], 'c', 0)).toEqual(['c', 'a', 'b'])
    expect(placed(['a', 'b', 'c'], 'a', 2)).toEqual(['b', 'c', 'a'])
    expect(placed(['a'], 'n', 9)).toEqual(['a', 'n'])
    expect(placed(['a'], 'n', -3)).toEqual(['n', 'a'])
  })
})

describe('pages', () => {
  const list = Array.from({ length: 14 }, (_, i) => i), same = () => undefined
  it('is one page when all of them fit', () => {
    expect(pagesOf(list, same, { item: 40, boxes: [14 * 40 + 13 * 4], pager: 32 })).toEqual([[list]])
  })
  it('loses none and repeats none, at every length', () => {
    for (let room = 0; room < 700; room += 7) for (const boxes of [[room], [room, room], [room, room / 2]]) {
      const pages = pagesOf(list, (i) => (i < 5 ? 'a' : 'b'), { item: 40, boxes, pager: 32 })
      expect(pages.flat(2)).toEqual(list)
      expect(pages.every((p) => p.length === boxes.length || p.length === 1 && boxes.length === 1)).toBe(true)
    }
  })
  it('leaves room for the arrows and for the lines between groups', () => {
    const [first] = pagesOf(list, same, { item: 40, boxes: [300], pager: 32 })
    expect(first[0].length * 40 + (first[0].length - 1) * 4).toBeLessThanOrEqual(268)
    const [lined] = pagesOf(list, (i) => String(i), { item: 40, boxes: [300], pager: 32 })
    expect(lined[0].length).toBeLessThan(first[0].length)
  })
  it('has a page even with nothing pinned', () => {
    expect(pagesOf([], same, { item: 40, boxes: [300], pager: 32 })).toEqual([[[]]])
  })
})

describe('what is searched for', () => {
  it('finds an app by its name first, then by other words for it', () => {
    expect(answers('mar', 'Markets', '')).toBeGreaterThan(answers('kets', 'Markets', ''))
    expect(answers('kets', 'Markets', '')).toBeGreaterThan(answers('stocks', 'Markets', 'stocks shares'))
    expect(answers('stocks', 'Markets', 'stocks shares')).toBeGreaterThan(0)
  })
  it('wants every word, and does not mind capitals or accents', () => {
    expect(answers('what app', 'WhatsApp', '')).toBeGreaterThan(0)
    expect(answers('what mail', 'WhatsApp', '')).toBe(0)
    expect(answers('CAFE', 'Café notes', '')).toBeGreaterThan(0)
  })
  it('takes another word from its start, a name from anywhere, and nothing for no words', () => {
    expect(answers('pin', 'Apps on the dock', 'typing opinion')).toBe(0)
    expect(answers('pin', 'Apps on the dock', 'typing pinned')).toBe(1)
    expect(answers('  ', 'Markets')).toBe(0)
    expect(answers('…', 'Markets')).toBe(0)
  })
  it("finds a setting by a person's own words", () => {
    const by = (words: string) => Object.entries(OTHER_WORDS).filter(([, also]) => answers(words, '', also)).map(([id]) => id)
    expect(by('start menu')).toEqual(['appearance.dock'])
    expect(by('dark mode')).toEqual(['appearance.theme'])
    expect(by('font size')).toEqual(['appearance.textSize'])
    expect(by('autostart')).toContain('desktop.startWithComputer')
  })
})

it('knows a bright wallpaper from a dark one', () => {
  expect(luminance(255, 255, 255)).toBeCloseTo(1)
  expect(luminance(0, 0, 0)).toBe(0)
  expect(luminance(0, 255, 0)).toBeGreaterThan(luminance(0, 0, 255))
})
