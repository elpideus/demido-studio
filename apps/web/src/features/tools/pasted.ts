/* The settings of a server as its maker's page gives them for other programs (`mcpServers` of Claude's and Cursor's file,
   `servers` of VS Code's): pasted where an address or a command goes, they fill the form. Nothing is added by it alone. */

export interface Pasted {
  name: string
  address?: string
  command?: string
  /** Where that is started. */
  folder?: string
  headers: { name: string; value: string }[]
  /** What it wants in its environment, by name: Demido starts a server with none of it. */
  env: string[]
}

const texts = (v: unknown): [string, string][] => (v && typeof v === 'object' && !Array.isArray(v) ? Object.entries(v).filter((e): e is [string, string] => typeof e[1] === 'string') : [])
const quoted = (s: string) => (/^[\w@%+=:,./~-]+$/.test(s) ? s : `'${s.replaceAll("'", `'\\''`)}'`)
/** Words that stand for a key of the person's own: they are to fill it in, so nothing is there. `Bearer ` before it stays. */
const forAKey = (value: string) => (/\$\{|\{\{|<[^>]+>|\b(your|my|xxx|replace)\b|[_-](key|token|here)\b|\.\.\.|…/i.test(value) ? /^bearer\s/i.test(value) ? 'Bearer ' : '' : value)

function one(name: string, v: unknown): Pasted | null {
  if (!v || typeof v !== 'object') return null
  const s = v as Record<string, unknown>
  const at = [s.url, s.serverUrl, s.httpUrl].find((u): u is string => typeof u === 'string' && /^https?:/.test(u))
  const args = Array.isArray(s.args) ? s.args.filter((a) => typeof a === 'string') : []
  const command = typeof s.command === 'string' && s.command.trim() ? [s.command.trim(), ...args].map(quoted).join(' ') : undefined
  if (!at && !command) return null
  const short = name.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^[_\d]+|_+$/g, '').slice(0, 40)
  return { name: short, ...(at ? { address: at } : { command, ...(typeof s.cwd === 'string' && s.cwd.trim() ? { folder: s.cwd.trim() } : {}) }), headers: at ? texts(s.headers).map(([n, value]) => ({ name: n, value: forAKey(value) })) : [], env: at ? [] : texts(s.env).map(([n]) => n) }
}

/** The servers in what was pasted, or null when it is no such settings. */
export function pasted(text: string): Pasted[] | null {
  const said = text.trim()
  if (!said.startsWith('{') && !/^"[\w .-]+"\s*:\s*\{/.test(said)) return null
  let all: unknown
  // A page often shows only the server's own part, without the brackets around it.
  for (const t of [said, `{${said.replace(/,$/, '')}}`]) { try { all = JSON.parse(t); break } catch { /* the other way, then */ } }
  if (!all || typeof all !== 'object') return null
  const o = all as Record<string, unknown>
  const within = o.mcpServers ?? o.servers ?? (o.mcp as Record<string, unknown> | undefined)?.servers ?? o
  const alone = one('', within)
  const found = alone ? [alone] : Object.entries(within as object).map(([name, v]) => one(name, v)).filter((s) => s !== null)
  return found.length ? found : null
}

/** Where the system keeps programs, and where people's installers put theirs: a server sees those anyway. */
const SEEN = /^\/(usr|bin|sbin|opt|etc|nix|lib\w*|System|Library|Applications)\/|^(~|\/home\/[^/]+|\/Users\/[^/]+)\/(\.(local|cargo|rustup|nvm|bun|deno|volta|pyenv|sdkman)|go|Library)\//
/** Parts of a project that are not all of it. */
const WITHIN = /[\\/](build|dist|out|src|bin|target|\.?venv|node_modules)([\\/].*)?$/
/** The folder a program of the person's own is in, as far as its command tells: the project's, not the built part's. */
export function folderOf(command: string): string {
  for (const [, one, two, bare] of command.matchAll(/'([^']*)'|"([^"]*)"|(\S+)/g)) {
    const word = one ?? two ?? bare
    if (!/^(~?\/|[A-Za-z]:[\\/])/.test(word) || SEEN.test(word)) continue
    const folder = word.replace(/[\\/][^\\/]*$/, '').replace(WITHIN, '')
    if (!/^(~|\/home\/[^/]+|\/Users\/[^/]+|[A-Za-z]:([\\/]Users([\\/][^\\/]+)?)?|\/[^/]*)?$/.test(folder)) return folder
  }
  return ''
}
