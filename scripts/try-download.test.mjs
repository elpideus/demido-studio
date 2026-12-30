// `node --test scripts/`: what of the trial of the downloads can be tried without installing anything. The rest runs in
// the release workflow, on machines that are thrown away.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { createServer } from 'node:http'
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { check, publicKey } from './minisign.mjs'
import { marked, parts, until } from './try-download.mjs'
import { useTool } from './try-tool.mjs'

const script = fileURLToPath(new URL('./try-download.mjs', import.meta.url))
function folder(t) {
  const dir = mkdtempSync(join(tmpdir(), 'demido-try-test-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  return dir
}

test('it does nothing on a machine that is not said to be thrown away', () => {
  const run = spawnSync(process.execPath, [script, '--in', '.', '--version', '0.1.0', '--platform', 'linux-x64'], { encoding: 'utf8' })
  assert.equal(run.status, 1)
  assert.match(run.stderr + run.stdout, /installs and removes programs.*--throw-away-machine/)
})

test('it waits for what comes, and not for ever', async () => {
  let asked = 0
  assert.equal(await until(5, () => ++asked === 2 && 'there'), 'there')
  assert.equal(await until(0, () => false), null)
})

test('a program that still runs for a moment is waited for before it is written to, and not for ever', { skip: process.platform !== 'linux' }, async (t) => {
  const app = join(folder(t), 'Some.AppImage')
  copyFileSync(process.execPath, app)
  chmodSync(app, 0o755)
  const runs = async (seconds) => {
    const child = spawn(app, ['-e', `console.log('runs'); setTimeout(() => {}, ${seconds * 1000})`])
    t.after(() => child.kill('SIGKILL'))
    await new Promise((there) => child.stdout.once('data', there))
    return child
  }
  await runs(1.5)
  const mark = await marked({ app }, 20)
  assert.match(readFileSync(app).subarray(-22).toString(), /marked by try-download$/)
  assert.equal(mark.gone(), false)
  await runs(60)
  await assert.rejects(marked({ app }, 1), /still runs, 1 seconds after/)
})

test("the window's program, the core and the page are found among what was installed, and nothing that is only named like them", { skip: process.platform === 'win32' }, (t) => {
  const dir = folder(t)
  const put = (...path) => {
    const at = join(dir, ...path)
    mkdirSync(dirname(at), { recursive: true })
    writeFileSync(at, '')
    return at
  }
  const files = [put('share', 'doc', 'not-demido'), put('bin', 'demido-desktop'), put('bin', 'demido'), put('bin', 'demido-whatsapp'), put('other', 'index.html'), put('lib', 'Demido Studio', 'ui', 'index.html')]
  const got = parts(files)
  assert.deepEqual([got.app, got.core, got.ui], [files[1], files[2], dirname(files[5])])
  assert.deepEqual(parts([]), { app: undefined, core: undefined, ui: undefined, files: [] })
})

/* A stand-in for an installed Demido: `tools install`, `own-servers` and `ask`, as far as the trial speaks to them. `ask`
   talks to the model server it was given, runs what the model chooses (`answer` is what its tool says), and tells it. */
function demido(dir, answer) {
  const at = join(dir, 'demido')
  writeFileSync(
    at,
    `#!${process.execPath}
const fs = require('fs'), path = require('path')
const [a, b, c] = process.argv.slice(2)
const seen = path.join(${JSON.stringify(dir)}, 'server')
const model = async (body) => {
  const said = await (await fetch('http://' + fs.readFileSync(seen, 'utf8') + '/v1/chat/completions', { method: 'POST', body: JSON.stringify(body) })).text()
  return JSON.parse(said.split('\\n')[0].slice(6)).choices[0].delta.content
}
const shape = { response_format: { json_schema: { schema: { properties: { tool: {}, args: {} } } } } }
const run = {
  tools: () => { fs.copyFileSync(c, path.join(${JSON.stringify(dir)}, 'installed')); fs.copyFileSync(c + '.minisig', path.join(${JSON.stringify(dir)}, 'installed.minisig')) },
  'own-servers': () => b === 'add' ? fs.writeFileSync(seen, c) : console.log(JSON.stringify([{ models: [{ facts: { id: 'own/one/stand-in' } }] }])),
  ask: async () => {
    const chosen = JSON.parse(await model({ messages: [{ role: 'user', content: 'How many?' }], ...shape }))
    if (chosen.tool !== 'word_count') throw new Error('it chose ' + chosen.tool)
    console.log(await model({ messages: [{ role: 'user', content: ${JSON.stringify(answer)} }] }))
  },
}
Promise.resolve(run[a]()).catch((e) => { console.error(e.message); process.exit(3) })
`,
  )
  chmodSync(at, 0o755)
  return at
}

for (const [name, answer, holds] of [
  ['a tool that ran is one whose answer came back to the model', 'notes.md: 3 words, 1 lines, 14 characters.', true],
  ['a tool that did not run is a fault, whatever the answer says', 'the tool could not be compiled', false],
]) {
  test(name, { skip: process.platform === 'win32' }, async (t) => {
    const dir = folder(t)
    writeFileSync(join(dir, 'key'), 'the key\n')
    const asked = []
    const api = createServer((req, res) => {
      asked.push(`${req.url} ${req.headers.authorization}`)
      res.end(JSON.stringify(req.url === '/api/v1/sessions' ? [{ id: 'one' }] : { sandbox: { kind: 'bubblewrap' } }))
    })
    await new Promise((up) => api.listen(0, '127.0.0.1', up))
    t.after(() => api.close())
    const use = useTool({ core: demido(dir, answer), env: { ...process.env, DEMIDO_HOME: dir }, folder: dir, address: `127.0.0.1:${api.address().port}` })
    if (!holds) return assert.rejects(use, /never came back to the model/)
    assert.deepEqual(await use, { said: answer, sandbox: { kind: 'bubblewrap' } })
    assert.deepEqual(asked, ['/api/v1/sessions Bearer the key', '/api/v1/sessions/one Bearer the key'])
    // The package is signed as a publisher signs one: with the key that it names itself.
    const names = spawnSync('tar', ['-tzf', join(dir, 'installed')], { encoding: 'utf8' }).stdout.trim().split('\n')
    assert.deepEqual(names, ['tool.json', 'guidance.md', 'tool.wasm'])
    const told = JSON.parse(spawnSync('tar', ['-xzOf', join(dir, 'installed'), 'tool.json'], { encoding: 'utf8' }).stdout)
    assert.ok(check(readFileSync(join(dir, 'installed')), readFileSync(join(dir, 'installed.minisig'), 'utf8'), publicKey(told.publisher_key)))
    assert.ok(existsSync(join(dir, 'tool', 'work', 'notes.md')))
  })
}
