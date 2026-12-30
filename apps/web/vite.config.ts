import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { fileURLToPath } from 'node:url'
import { readFileSync } from 'node:fs'
import type { Plugin, ProxyOptions } from 'vite'
import { changeable } from './changeable.ts'

const path = (p: string) => fileURLToPath(new URL(p, import.meta.url))

/** The emoji picker's data (emojibase-data, MIT), served from Demido's own files: never fetched from a CDN. */
function emojibase(): Plugin {
  const files = ['data', 'messages']
  const read = (f: string) => readFileSync(path(`./node_modules/emojibase-data/en/${f}.json`))
  return {
    name: 'demido-emojibase',
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const f = files.find((x) => req.url?.endsWith(`/emojibase/en/${x}.json`))
        if (!f) return next()
        res.setHeader('content-type', 'application/json')
        res.end(read(f))
      })
    },
    generateBundle() {
      for (const f of files) this.emitFile({ type: 'asset', fileName: `emojibase/en/${f}.json`, source: read(f) })
    },
  }
}

/** Every style file says first which layer goes over which. The first file the page loads settles that for good, and which
    one is first is up to how the build is split: with a file of an app before the brand's, the app's own styles would lose
    to the brand's. `scripts/check-bundle.mjs` looks at what was built. */
const LAYERS = '@layer demido.base, demido.components, demido.app;'
const layers = (): Plugin => ({
  name: 'demido-layers',
  enforce: 'pre',
  transform: (code, id) => (/\.css$/.test(id) && code.includes('@layer demido.') ? { code: `${LAYERS}${code}`, map: null } : undefined),
})

/** The core `pnpm app:dev` talks to: `pnpm core:dev`'s, a throw-away one, unless DEMIDO_DEV_CORE names another. Never the
    default port of a Demido someone uses (7341): a window being worked on must not reach a person's own data unasked. */
const CORE = process.env.DEMIDO_DEV_CORE || 'http://127.0.0.1:7342'

/** The core answers only to its own address, and changes only what its own pages ask. The pages of this dev server stand
    in for those, and no others: a request another site set off keeps its own origin, and is refused. */
const asTheCores = (ask: { getHeader(name: string): unknown; setHeader(name: string, value: string): unknown }, from: { headers: { host?: string; origin?: string } }) => {
  if (from.headers.origin && from.headers.origin === `http://${from.headers.host}`) ask.setHeader('origin', new URL(CORE).origin)
}
const core: ProxyOptions = {
  target: CORE,
  changeOrigin: true,
  ws: true,
  configure: (proxy) => {
    proxy.on('proxyReq', asTheCores)
    proxy.on('proxyReqWs', asTheCores)
  },
}

// The same build runs in two places: inside the desktop shell, and served by a Demido server. Relative base + hash
// routing keep it working from any folder or host.
export default defineConfig({
  base: './',
  plugins: [changeable({ root: path('.'), brand: path('../../brand') }), react(), emojibase(), layers()],
  resolve: {
    alias: {
      '@': path('./src'),
      '@brand': path('../../brand'),
    },
  },
  server: { host: '127.0.0.1', port: 5173, strictPort: true, fs: { allow: [path('../..')] }, proxy: { '/api': core, '/enter': core } },
  // Files that lead from the built code back to its lines are for looking for a fault in it: `DEMIDO_MAPS=yes pnpm app:build`.
  // They are bigger than all the rest, and nobody else has a use for them.
  build: { outDir: 'dist', sourcemap: process.env.DEMIDO_MAPS === 'yes', chunkSizeWarningLimit: 900 },
})
