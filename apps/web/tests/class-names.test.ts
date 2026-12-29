/* A class name belongs to one screen: given a look in two files, it paints one screen with the other's. That happened when
   pictures got a window of their own: its black background was the theme gallery's in Settings. */
import { expect, it } from 'vitest'

const sheets = import.meta.glob<string>('../src/**/*.css', { query: '?raw', import: 'default', eager: true })
/** Those that are one thing on purpose, with its rules in two files. */
const ONE_THING = new Set(['call', 'd-select', 'dock', 'dock__items', 'wa__keyboard'])

it('gives no class name a look of its own in two files', () => {
  expect(Object.keys(sheets).length).toBeGreaterThan(15)
  const where = new Map<string, Set<string>>()
  for (const [file, text] of Object.entries(sheets)) {
    for (const [, all] of text.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{};]+)\{/g)) {
      if (all!.trim().startsWith('@')) continue
      // The class alone; what is said of it inside something else is that something's.
      for (const one of all!.split(/,(?![^(]*\))/)) {
        const name = one.match(/^\s*\.([A-Za-z][\w-]*)\s*$/)?.[1]
        if (name) where.set(name, (where.get(name) ?? new Set()).add(file))
      }
    }
  }
  expect([...where].filter(([name, files]) => files.size > 1 && !ONE_THING.has(name)).map(([name, files]) => `${name}: ${[...files].join(', ')}`)).toEqual([])
})
