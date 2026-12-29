/* The tools that came from elsewhere, as the core keeps them: packages the person installed, programs that offer tools,
   skills, and lists of tools to install from. How each is read, and what is said of it in more than one place. */
import { useEffect } from 'react'
import { create } from 'zustand'
import { coreGet, onCoreEvent } from '@/data/core'
import { change, refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import type { Audit } from '@/desktop/audit'
import type { Reach } from './built-in'

export interface Asks { folder: 'none' | 'read' | 'write'; network: string[] }
export interface Manifest { name: string; version: string; publisher: string; publisher_key: string; about: string; does: string; args: { name: string; kind: string; optional: boolean }[]; asks: Asks; updates: string | null }
export interface Installed { manifest: Manifest; key_id: string; installed_at: number; guidance: string; edited: boolean; does: string }
export interface Checked { manifest: Manifest; key_id: string; replaces: string | null; asks_more: string[]; asks_said: string }
export interface Latest { version: string; package: string; signature: string }
export interface Looked { checked: Checked; audit: Audit | null }
export interface Listed { name: string; version: string; publisher: string; publisher_key: string; about: string; asks: Asks; package: string; signature: string; home: string | null }
export interface ToolList { url: string; key: string; key_id: string; name: string; tools: Listed[]; read_at: number; problem: string | null }
export interface McpServer { name: string; command: string; tools: { name: string; description: string }[]; added_at: number }
export interface Skill { name: string; description: string; text: string; added_at: number }

export const INSTALLED = '/tools/installed', SERVERS = '/tools/mcp', SKILLS = '/tools/skills', LISTS = '/tools/lists'
export const at = (path: string, name: string) => `${path}/${encodeURIComponent(name)}`

/** All of them, read once each and again when the core tells that one changed, here or in another window. */
export function useKept() {
  const installed = useRead<Installed[]>(INSTALLED), servers = useRead<McpServer[]>(SERVERS), skills = useRead<Skill[]>(SKILLS), lists = useRead<ToolList[]>(LISTS)
  useEffect(() => {
    const stop = ['tool.installed', 'tool.removed', 'tool.edited', 'tool.list_added', 'tool.list_removed', 'mcp.added', 'mcp.removed', 'skill.added', 'skill.removed'].map((kind) => onCoreEvent(kind, () => refresh('/tools/')))
    return () => stop.forEach((s) => s())
  }, [])
  return { installed, servers, skills, lists }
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
export const newerOf = (m: Manifest, latest: Latest | 'looking' | undefined) => (latest && latest !== 'looking' && latest.version !== m.version ? latest.version : null)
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
export const why = (e: unknown) => { const said = (e as Error).message.trim().replace(/\.$/, ''); return `${said.charAt(0).toLocaleUpperCase()}${said.slice(1)}.` }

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

/** A skill as its file is: its name and description at the top, then its text. */
export const skillFile = (s: Pick<Skill, 'name' | 'description' | 'text'>) => `---\nname: ${s.name}\ndescription: ${s.description}\n---\n\n${s.text}\n`
