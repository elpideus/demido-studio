import { defineConfig } from 'vitest/config'
import react from '@vitejs/plugin-react'
import { fileURLToPath } from 'node:url'

const path = (p: string) => fileURLToPath(new URL(p, import.meta.url))

// How the window behaves, checked against a core that is made up in the test (tests/fake-core.ts). The tests are beside
// the source and not in it: the build ships src/ with the window, for changing it while it runs (changeable.ts).
// What the build says of the window's own parts (changeable.ts): in a test there are none to change.
const noParts = { name: 'no-parts', resolveId: (id: string) => (id === 'virtual:demido-parts' ? '\0parts' : undefined), load: (id: string) => (id === '\0parts' ? 'export const files = {}; export const parts = {}' : undefined) }

export default defineConfig({
  plugins: [react(), noParts],
  resolve: { alias: { '@': path('./src'), '@brand': path('../../brand') } },
  test: { environment: 'jsdom', environmentOptions: { jsdom: { url: 'http://localhost/' } }, include: ['tests/**/*.test.{ts,tsx}'], setupFiles: ['tests/set-up.ts'], restoreMocks: true, unstubGlobals: true, maxWorkers: 4 },
})
