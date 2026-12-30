/* The tools that came from elsewhere, as the core keeps them: packages the person installed, programs that offer tools,
   skills, and lists of tools to install from. How each is read, and what is said of it in more than one place. */
import { useEffect } from 'react'
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { change, refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import type { Audit } from '@/desktop/audit'
import type { Reach } from './built-in'

export interface Asks { folder: 'none' | 'read' | 'write'; network: string[] }
export interface Manifest { name: string; version: string; publisher: string; publisher_key: string; about: string; does: string; args: { name: string; kind: string; optional: boolean }[]; asks: Asks; updates: string | null; licence?: string | null }
/** Something that came with a thing and is not used, or cannot be, and why. */
export interface LeftOut { name: string; why: string }
export interface Installed { manifest: Manifest; key_id: string; installed_at: number; guidance: string; edited: boolean; does: string }
/** `mark`: which package it is, to the byte. A yes names it, so that another one put there meanwhile is not taken. */
export interface Checked { manifest: Manifest; mark: string; key_id: string; replaces: string | null; asks_more: string[]; asks_said: string; left_out?: LeftOut[] }
export interface Latest { version: string; package: string; signature: string; /** Newer than the one installed. */ newer: boolean }
export interface Looked { checked: Checked; audit: Audit | null }
export interface Listed { name: string; version: string; publisher: string; publisher_key: string; about: string; asks: Asks; package: string; signature: string; home: string | null }
export interface ToolList { url: string; key: string; key_id: string; name: string; tools: Listed[]; read_at: number; problem: string | null }

/** What a tool of a server is given, as the server describes it (JSON Schema). */
export type Schema = Record<string, unknown>
/** A tool of a server's. `hints`: what the server says of it, which decides nothing. `held`: it changed, and waits for the
    person. `offered_as`: the name a model asks for it by. */
export interface ServerTool { name: string; title?: string; description: string; input_schema: Schema; hints?: { only_reads?: boolean; destroys?: boolean }; held?: boolean; goes_ahead?: boolean; offered_as: string }
export interface ServerPrompt { name: string; title?: string; description?: string; arguments?: { name: string; description?: string; required?: boolean }[] }
export interface ServerResource { uri: string; name: string; title?: string; description?: string; mime_type?: string; has_blanks?: boolean }
export interface SignedIn { issuer: string; client_id: string; client_from: 'made' | 'document' | 'person'; signed_in: boolean; scopes?: string[]; expires_at?: number | null; renews?: boolean; since?: number }
/** An MCP server: a program on this computer (`command`), or one at an address. `wants`: it asks for a sign-in, or for more
    than the one there is. `changed`: what is not as it was when the person said yes to it. */
export interface McpServer {
  name: string; command: string; folder?: string; address?: string; near?: boolean; headers?: string[]; title?: string; version?: string; speaks?: string; instructions?: string
  tools: ServerTool[]; prompts?: ServerPrompt[]; resources?: ServerResource[]; left_out?: LeftOut[]
  models_read?: boolean; models_use_prompts?: boolean; sign_in?: SignedIn; wants?: 'sign_in' | 'more'
  changed?: { tools?: ServerTool[]; instructions?: string; seen_at: number }
  added_at: number; read_at?: number; from?: string
}
/** A skill. `top`: what stands at the top of its file, as written. `allowed_tools`: what it asks to use unasked, which it is
    not given. */
export interface Skill {
  name: string; description: string; text: string; top?: string; added_at: number
  licence?: string; compatibility?: string; version?: string; author?: string; allowed_tools?: string[]
  files?: { path: string; size: number }[]; left_out?: LeftOut[]; offered_as?: string
}

export const INSTALLED = '/tools/installed', SERVERS = '/tools/mcp', SKILLS = '/tools/skills', LISTS = '/tools/lists', OFF = '/tools/off'
export const at = (path: string, name: string) => `${path}/${encodeURIComponent(name)}`

/** All of them, read once each and again when the core tells that one changed, here or in another window. */
export function useKept() {
  const installed = useRead<Installed[]>(INSTALLED), servers = useRead<McpServer[]>(SERVERS), skills = useRead<Skill[]>(SKILLS), lists = useRead<ToolList[]>(LISTS)
  useEffect(() => {
    const stop = ['tool.installed', 'tool.removed', 'tool.edited', 'tool.list_added', 'tool.list_removed', 'tool.switched', 'mcp.added', 'mcp.changed', 'mcp.read', 'mcp.agreed', 'mcp.set', 'mcp.wants', 'mcp.signed_in', 'mcp.signed_out', 'mcp.removed', 'skill.added', 'skill.removed'].map((kind) => onCoreEvent(kind, () => refresh('/tools/')))
    return () => stop.forEach((s) => s())
  }, [])
  return { installed, servers, skills, lists }
}

/* ───────── on and off ───────── */

/** What is off, everywhere and in one session: each `tool:<name>`, `server:<name>` or `skill:<name>`. */
export interface Off { everywhere: string[]; session: string[] }
const offAt = (session?: string) => (session ? `${OFF}?session=${encodeURIComponent(session)}` : OFF)
const NONE: Off = { everywhere: [], session: [] }

/** What is off now. `ready`: it is known. */
export function useOff(session?: string): Off & { ready: boolean } {
  const { data } = useRead<Off>(offAt(session))
  useEffect(() => {
    const stop = ['tool.switched', 'session.tool_switched'].map((kind) => onCoreEvent(kind, () => refresh(OFF)))
    return () => stop.forEach((s) => s())
  }, [])
  return { ...(data ?? NONE), ready: Boolean(data) }
}
/** Switches things off, or on again: everywhere, or in one session. Shown at once, and put back when the core refuses. */
export async function switchOff(what: string[], off: boolean, session?: string) {
  const key = offAt(session)
  const turn = (all: string[]) => (off ? [...new Set([...all, ...what])] : all.filter((w) => !what.includes(w)))
  change<Off>(key, (was) => (was ? (session ? { ...was, session: turn(was.session) } : { ...was, everywhere: turn(was.everywhere) }) : was))
  try {
    const now = await coreSend<Off>('PUT', OFF, { what, off, session })
    change<Off>(key, () => now)
  } catch (e) {
    refresh(OFF)
    toast(`That was not switched ${off ? 'off' : 'on'}. ${why(e)}`, undefined, 'task-failed')
  }
}

/** Reads every list again from where it is kept. */
export async function readLists() {
  try {
    const all = await coreGet<ToolList[]>(`${LISTS}?now=true`)
    change<ToolList[]>(LISTS, () => all)
    const bad = all.filter((l) => l.problem).length
    if (bad) toast(`${bad === all.length ? 'No list' : bad === 1 ? 'One list' : `${bad} lists`} could${bad === all.length ? '' : ' not'} be read again. What was read before is still here.`, undefined, 'task-failed')
    else toast(all.length === 1 ? 'The list was read again.' : 'The lists were read again.', undefined, 'task-done')
  } catch (e) { toast(`The lists were not read. ${why(e)}`, undefined, 'task-failed') }
}

/* ───────── a newer version ───────── */

/** What each publisher announced when the person looked, by the tool's name; `looking` while it is asked for. */
export const useLatest = create<Record<string, Latest | 'looking' | undefined>>(() => ({}))
/** Whether a newer version was announced, as far as it was looked for. */
/** Whether one version comes after another, as versions count: number by number, and a trial of one before it. */
export function comesAfter(a: string, b: string): boolean {
  const [[an, ap], [bn, bp]] = [a, b].map((v) => { const at = v.search(/[-+]/); return at < 0 ? [v, ''] : [v.slice(0, at), v[at] === '-' ? v.slice(at) : ''] }) as [[string, string], [string, string]]
  const by = (x: string, y: string) => x.localeCompare(y, 'en', { numeric: true })
  return by(an, bn) > 0 || (by(an, bn) === 0 && ap !== bp && (!ap || (Boolean(bp) && by(ap, bp) > 0)))
}
export const newerOf = (m: Manifest, latest: Latest | 'looking' | undefined) => (latest && latest !== 'looking' && latest.newer && latest.version !== m.version ? latest.version : null)
async function ask({ manifest: m }: Installed) {
  useLatest.setState({ [m.name]: 'looking' })
  try {
    const latest = await coreGet<Latest>(`${at(INSTALLED, m.name)}/latest`)
    useLatest.setState({ [m.name]: latest })
    return newerOf(m, latest)
  } catch (e) {
    useLatest.setState({ [m.name]: undefined })
    throw e
  }
}
export async function lookForUpdate(tool: Installed) {
  const m = tool.manifest
  try {
    if (!(await ask(tool))) toast(`${called(m.name)} ${m.version} is the newest.`, undefined, 'task-done')
  } catch (e) {
    toast(`Demido could not find out whether ${called(m.name)} has a newer version. ${why(e)}`, undefined, 'task-failed')
  }
}
/** The same for all that announce new versions, one after another, and told once. */
export async function lookForUpdates(tools: Installed[]) {
  const newer: string[] = [], unknown: string[] = []
  for (const t of tools) await ask(t).then((v) => { if (v) newer.push(called(t.manifest.name)) }, () => { unknown.push(called(t.manifest.name)) })
  const few = (names: string[]) => (names.length > 3 ? `${names.slice(0, 3).join(', ')} and ${names.length - 3} more` : names.join(', '))
  toast([newer.length ? `There is a newer version of ${few(newer)}.` : unknown.length === tools.length ? '' : 'No newer version was found.', unknown.length ? `Demido could not find out about ${few(unknown)}.` : ''].filter(Boolean).join(' '), undefined, unknown.length ? 'task-failed' : 'task-done')
}

/* ───────── in words ───────── */

/** Why something was refused, as a sentence: some of the core's reasons are the end of one. */
// A name of a server (id.example.com) stays as it is written: a person compares it with the one in their browser.
export const why = (e: unknown) => { const said = (e as Error).message.trim().replace(/\.$/, ''); return /^\S+\.\S/.test(said) ? `${said}.` : `${said.charAt(0).toLocaleUpperCase()}${said.slice(1)}.` }

/** `moon_phase` as a person writes it: "Moon phase". */
export function called(name: string): string {
  const words = name.replace(/[_-]+/g, ' ').trim() || name
  return words.charAt(0).toLocaleUpperCase() + words.slice(1)
}
export const folderSaid = (a: Asks) => (a.folder === 'write' ? 'Reads and changes files in the session’s folder' : a.folder === 'read' ? 'Reads files in the session’s folder' : 'Nothing of your files')
export const internetSaid = (a: Asks) => (a.network.length ? `Only ${a.network.join(', ')}` : 'Nothing from the internet')
/** The most telling of what it may do, for a row. */
export const inShort = (a: Asks) => [a.folder === 'write' ? 'Changes files' : a.folder === 'read' ? 'Reads files' : '', a.network.length ? `Reads ${a.network[0]}${a.network.length > 1 ? ` and ${a.network.length - 1} more` : ''}` : ''].filter(Boolean).join(' · ') || 'Only what it is given'
/** What a package reaches, as the core decides whether to ask. */
export const reachOf = (a: Asks): Reach => (a.folder === 'write' ? 'Changes' : a.network.length ? 'Network' : a.folder === 'read' ? 'Reads' : 'Nothing')
/** How a model asks for it. */
export const asksFor = (m: Manifest) => `${m.name}(${m.args.map((a) => `${a.name}${a.optional ? '?' : ''}: ${a.kind}`).join(', ')})`

/** What a server is known by: its own title, or the name the person gave it. */
export const serverCalled = (s: Pick<McpServer, 'name' | 'title'>) => s.title ?? called(s.name)
/** The host of an address, for a line of words. */
export const hostOf = (address: string) => { try { return new URL(address).host } catch { return address } }
/** Something of a server's as a person writes it. */
export const titled = (t: { name: string; title?: string }) => t.title ?? called(t.name)

/** A skill as its file is: what stands at its top, then its text. One brought in before that was kept has its name and
    description there. */
export const skillFile = (s: Pick<Skill, 'name' | 'description' | 'text' | 'top'>) => `---\n${s.top?.trim() || `name: ${s.name}\ndescription: ${s.description}`}\n---\n\n${s.text}\n`
