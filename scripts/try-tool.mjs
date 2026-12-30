/* One WASM tool, run by an installed Demido: `tools/word-count`, packed and signed with a key of a moment's own, installed, and
   used in a session (DECISIONS C7 to C9). It proves what an installed program may be refused by its system: making machine code
   while it runs (macOS's hardened runtime, DECISIONS F53).

   No model is downloaded for it. A stand-in on this computer, added as one of the person's own model servers, asks for the tool
   once and then answers; the tool's own answer comes back to it, and that is what is looked at. */
import { spawn, spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { newKey } from './minisign.mjs'

const TOOL = fileURLToPath(new URL('../tools/word-count/package', import.meta.url))
/** What word_count says of the file that is counted here. */
const COUNTED = 'notes.md: 3 words, 1 lines, 14 characters.'

/** The tool's package and its signature beside it. */
function pack(folder) {
  const key = newKey()
  const inside = join(folder, 'package')
  mkdirSync(inside, { recursive: true })
  for (const name of ['guidance.md', 'tool.wasm']) copyFileSync(join(TOOL, name), join(inside, name))
  writeFileSync(join(inside, 'tool.json'), JSON.stringify({ ...JSON.parse(readFileSync(join(TOOL, 'tool.json'), 'utf8')), publisher_key: key.public }))
  const to = join(folder, 'word_count.demido-tool')
  // macOS's tar would add files of its own beside each; the package holds these three and nothing else.
  const tar = spawnSync('tar', ['-czf', 'word_count.demido-tool', '-C', 'package', 'tool.json', 'guidance.md', 'tool.wasm'], { cwd: folder, encoding: 'utf8', env: { ...process.env, COPYFILE_DISABLE: '1' } })
  if (tar.status !== 0) throw new Error(`the tool could not be packed: ${tar.error?.message ?? tar.stderr}`)
  writeFileSync(`${to}.minisig`, key.sign(readFileSync(to), 'word_count.demido-tool'))
  return to
}

/** A model server that is asked as OpenAI's API is. `came` says whether the tool's answer reached it. */
async function standIn() {
  let came = false
  let chose = false
  const server = createServer(async (req, res) => {
    let text = ''
    for await (const piece of req) text += piece
    if (!req.url.includes('/chat/completions')) {
      const known = req.url.endsWith('/models')
      res.writeHead(known ? 200 : 404, { 'content-type': 'application/json' })
      return res.end(JSON.stringify(known ? { object: 'list', data: [{ id: 'stand-in', object: 'model' }] } : {}))
    }
    const body = JSON.parse(text)
    came ||= text.includes(COUNTED)
    // Asked in a fixed shape, it is to decide something: which tool, or a name for the session.
    const shape = body.response_format?.json_schema?.schema?.properties
    let said = 'Three words.'
    if (shape?.tool) {
      said = JSON.stringify(chose ? { tool: 'none', args: {} } : { tool: 'word_count', args: { path: 'notes.md' } })
      chose = true
    } else if (shape) said = JSON.stringify({ title: 'Counting', tags: [] })
    const tell = (event) => res.write(`data: ${JSON.stringify(event)}\n\n`)
    res.writeHead(200, { 'content-type': 'text/event-stream' })
    tell({ choices: [{ index: 0, delta: { content: said }, finish_reason: null }] })
    tell({ choices: [{ index: 0, delta: {}, finish_reason: 'stop' }] })
    tell({ choices: [], usage: { prompt_tokens: 10, completion_tokens: 2, total_tokens: 12 } })
    res.end('data: [DONE]\n\n')
  })
  await new Promise((up) => server.listen(0, '127.0.0.1', up))
  return { address: `127.0.0.1:${server.address().port}`, came: () => came, close: () => { server.closeAllConnections(); server.close() } }
}

/** Installs the tool in the Demido that runs and has it used once; throws when it was not. Gives back what the tool said, and
    the sandbox that Demido has for the programs of a model, which it tells with each session. */
export async function useTool({ core, env, folder, address }) {
  const place = join(folder, 'tool')
  const work = join(place, 'work')
  mkdirSync(work, { recursive: true })
  writeFileSync(join(work, 'notes.md'), 'one two three\n')
  // Beside this program, not instead of it: the stand-in must go on answering while Demido's command runs.
  const demido = (...words) =>
    new Promise((done, failed) => {
      const run = spawn(core, words, { env, stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true, timeout: 120_000 })
      let [said, aside] = ['', '']
      run.stdout.on('data', (piece) => (said += piece))
      run.stderr.on('data', (piece) => (aside += piece))
      run.on('error', failed)
      run.on('close', (code) => (code === 0 ? done(said.trim()) : failed(new Error(`demido ${words.slice(0, 2).join(' ')} ended with ${code}: ${aside.trim()} ${said.trim()}`))))
    })
  const model = await standIn()
  try {
    await demido('tools', 'install', pack(place), '--yes')
    await demido('own-servers', 'add', model.address)
    const [server] = JSON.parse(await demido('own-servers', 'list', '--json'))
    const said = await demido('ask', '--model', server.models[0].facts.id, '--folder', work, '--level', 'autonomous', 'How', 'many', 'words', 'are', 'in', 'notes.md?')
    if (!model.came()) throw new Error(`the tool's answer ("${COUNTED}") never came back to the model. Demido said:\n${said}`)
    // The key of this trial's own data folder, as Demido's command uses it.
    const get = async (path) => (await fetch(`http://${address}/api/v1/${path}`, { headers: { authorization: `Bearer ${readFileSync(join(env.DEMIDO_HOME, 'key'), 'utf8').trim()}` } })).json()
    const [{ id }] = await get('sessions')
    return { said: COUNTED, sandbox: (await get(`sessions/${id}`)).sandbox }
  } finally {
    model.close()
  }
}
