// A throw-away core for `pnpm app:dev` (the window as it is being worked on, at http://127.0.0.1:5173) to talk to. It has a
// home of its own, core/target/scratch-home, kept from one run to the next: delete that folder to start over. Nothing of
// a Demido used on this computer is read or changed: another folder, another port, and keys in a file of its own.
//
//     pnpm core:dev                     in one terminal; Enter there prints a new link, Ctrl+C stops it
//     pnpm app:dev                      in another
//
// DEMIDO_PROGRAM: a built demido to run, instead of building this one. DEMIDO_HOME, PORT, WINDOW: another home, another
// port (then DEMIDO_DEV_CORE for `pnpm app:dev`), the address the window is at.
import { spawn } from 'node:child_process'
import { mkdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const REPO = fileURLToPath(new URL('../..', import.meta.url))
const HOME = process.env.DEMIDO_HOME || `${REPO}core/target/scratch-home`
const PORT = process.env.PORT || '7342'
const WINDOW = process.env.WINDOW || 'http://127.0.0.1:5173'
const env = { ...process.env, DEMIDO_HOME: HOME, DEMIDO_VAULT: 'file' }
const demido = (args, stdio) => (process.env.DEMIDO_PROGRAM
  ? spawn(process.env.DEMIDO_PROGRAM, args, { env, stdio })
  : spawn('cargo', ['run', '--quiet', '--manifest-path', `${REPO}core/Cargo.toml`, '--', ...args], { env, stdio }))

mkdirSync(HOME, { recursive: true })
const core = demido(['serve', '--listen', `127.0.0.1:${PORT}`], ['ignore', 'inherit', 'inherit'])
core.on('error', (e) => { console.error(`The core did not start: ${e.message}`); process.exit(1) })
core.on('exit', (code) => process.exit(code ?? 0))
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => core.kill(signal))

/** The link that signs a browser in, at the window's own address: it works once, for a minute. */
function link() {
  const open = demido(['open', '--print'], ['ignore', 'pipe', 'inherit'])
  let said = ''
  open.stdout.on('data', (d) => { said += d })
  open.on('close', () => {
    const at = /\/enter\?code=\S+/.exec(said)
    if (at) console.log(`\nOpen ${WINDOW}${at[0]}\nIt signs this browser in, once, within a minute. Press Enter for another.\n`)
  })
}
const up = async () => { try { return (await fetch(`http://127.0.0.1:${PORT}/api/v1/health`)).ok } catch { return false } }
while (!(await up())) await new Promise((r) => setTimeout(r, 500))
link()
process.stdin.on('data', link)
