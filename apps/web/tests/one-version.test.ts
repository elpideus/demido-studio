/* The window has one version of each screen: the one that shows what the core has. */
import { expect, it } from 'vitest'

const files = Object.keys(import.meta.glob('../src/**/*.{ts,tsx}'))

it('has no second version of a screen beside the first', () => {
  expect(files.length).toBeGreaterThan(50)
  expect(files.filter((f) => /\/real[^/]*\.tsx$/.test(f))).toEqual([])
})
