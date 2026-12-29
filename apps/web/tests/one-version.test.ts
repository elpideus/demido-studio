/* The window has one version of each screen: the one that shows what the core has. */
import { expect, it } from 'vitest'

const files = import.meta.glob<string>('../src/**/*.{ts,tsx}', { eager: true, query: '?raw', import: 'default' })
// Its preview is taken out in a step of its own; then this goes, and `src/data/store.ts` with it.
const others = Object.entries(files).filter(([f]) => !f.startsWith('../src/features/messages/'))

it('has no second version of a screen beside the first', () => {
  expect(others.length).toBeGreaterThan(50)
  expect(others.filter(([f]) => /\/real[^/]*\.tsx$/.test(f)).map(([f]) => f)).toEqual([])
})

it('asks for settings and notices where they are', () => {
  expect(others.filter(([, text]) => text.includes("'@/data/store'")).map(([f]) => f)).toEqual([])
})
