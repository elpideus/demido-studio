// Runs the check of the ported Telegram call code in Node (src/features/messages/tgcalls/check.ts; DECISIONS G49):
// bundled by Vite into a temporary folder, then run.
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, dirname } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { build } from 'vite'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const out = mkdtempSync(join(tmpdir(), 'demido-tgcalls-'))
try {
  await build({
    root,
    configFile: false,
    logLevel: 'warn',
    ssr: { noExternal: true },
    build: { ssr: join(root, 'src/features/messages/tgcalls/check.ts'), outDir: out, emptyOutDir: true, rollupOptions: { output: { entryFileNames: 'check.mjs' } } },
  })
  const { check } = await import(pathToFileURL(join(out, 'check.mjs')).href)
  await check()
  console.log('All checks passed.')
} finally {
  rmSync(out, { recursive: true, force: true })
}
