/* The window has one version of each screen: the one that shows what the core has. */
import { expect, it } from 'vitest'

const files = Object.keys(import.meta.glob('../src/**/*.{ts,tsx}'))

it('has no second version of a screen beside the first', () => {
  expect(files.length).toBeGreaterThan(50)
  expect(files.filter((f) => /\/real[^/]*\.tsx$/.test(f))).toEqual([])
})

const pages = import.meta.glob<string>('../src/features/*/index.tsx', { query: '?raw', import: 'default', eager: true })
it('gives out every page, so that a change to it is drawn', () => {
  // `app/swap.tsx` puts a change in the place of a component a file exports: one it keeps to itself says "in use", and
  // is never seen.
  const kept = Object.entries(pages).flatMap(([file, text]) => {
    const page = text.match(/\bPage: ([A-Z]\w*)/)?.[1]
    if (!page) return [`${file} has no page`]
    const givenOut = new RegExp(`export (default )?function ${page}\\b`).test(text), fromElsewhere = new RegExp(`import \\{[^}]*\\b${page}\\b[^}]*\\} from`).test(text)
    return givenOut || fromElsewhere ? [] : [`${file}: ${page}`]
  })
  expect(Object.keys(pages).length).toBeGreaterThan(15)
  expect(kept).toEqual([])
})
