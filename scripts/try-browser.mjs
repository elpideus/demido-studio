/* Demido's browser, downloaded and opened by an installed Demido (DECISIONS Z2, F53). It proves what a system may refuse only to an
   installed program: starting a browser it fetched itself, whose own sandbox needs what Ubuntu allows to programs it knows. */
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

/** A page that is there for examples, and small. */
const PAGE = 'https://example.com/'

/** Opens a page as the person does, and takes a picture of it; throws when it does not open. Gives back what runs. */
export async function openTab({ home, address, owner = 'person:private' }) {
  const ask = async (path, body) => {
    const headers = { authorization: `Bearer ${readFileSync(join(home, 'key'), 'utf8').trim()}`, 'content-type': 'application/json' }
    const got = await fetch(`http://${address}/api/v1/browser${path}`, { headers, method: body ? 'POST' : 'GET', body: body && JSON.stringify(body), signal: AbortSignal.timeout(90_000) })
    if (!got.ok) throw new Error(`${body ? 'POST' : 'GET'} browser${path} was answered with ${got.status}: ${await got.text()}`)
    return got
  }
  const place = `/places/${encodeURIComponent(owner)}`
  await ask(`${place}/tabs`, { address: PAGE })
  const tab = async () => (await (await ask('/tabs')).json()).flatMap((group) => group.tabs).find((t) => t.address === PAGE)
  let open = null
  for (let i = 0; i < 60 && !open?.title; i++) {
    await new Promise((done) => setTimeout(done, 500))
    open = await tab()
  }
  if (!open?.title) throw new Error(`${PAGE} did not open within half a minute: ${JSON.stringify(open ?? null)}`)
  const picture = Buffer.from(await (await ask(`${place}/picture`)).arrayBuffer())
  if (picture.length < 1000) throw new Error(`the picture of ${PAGE} holds ${picture.length} bytes`)
  const { running, kept } = await (await ask('')).json()
  if (!running) throw new Error('the browser does not run after a tab was opened')
  return `it runs${kept?.version ? ` (${kept.version})` : ''}, opened ${PAGE} ("${open.title}") and gave a picture of it`
}

/** Downloads the browser with Demido's own command, then opens a tab. */
export async function useBrowser({ core, env, address }) {
  const got = spawnSync(core, ['browser', 'install'], { env, encoding: 'utf8', windowsHide: true, timeout: 10 * 60_000 })
  if (got.status !== 0) throw new Error(`demido browser install ended with ${got.status}: ${(got.error?.message ?? got.stderr ?? '').trim()}`)
  return openTab({ home: env.DEMIDO_HOME, address })
}
