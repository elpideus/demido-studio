import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { fileURLToPath } from 'node:url'
import { readFileSync } from 'node:fs'
import type { Plugin } from 'vite'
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

// The same build runs in three places: inside the desktop shell, served by a Demido server, and as static
// files for the interactive preview. Relative base + hash routing keep it working from any folder or host.
export default defineConfig({
  base: './',
  plugins: [changeable({ root: path('.'), brand: path('../../brand') }), react(), emojibase()],
  resolve: {
    alias: {
      '@': path('./src'),
      '@brand': path('../../brand'),
    },
  },
  server: { host: '127.0.0.1', port: 5173, strictPort: true, fs: { allow: [path('../..')] } },
  preview: { host: '127.0.0.1', port: 5174, strictPort: true },
  build: { outDir: 'dist', sourcemap: true, chunkSizeWarningLimit: 900 },
})
