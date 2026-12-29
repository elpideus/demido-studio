/* Model servers of the person's own: LM Studio, Ollama, llama.cpp's server, vLLM, on this computer, on another at home, or
   further away. Their models are used in sessions like any other (named `own/<server>/<model>`), and cost nothing.

   Demido looks at them behind and says when something changed (`provider.own.looked`). Coming back to the window has it
   look again too: a server is often started in another program a moment before. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'
import type { KeyFacts, RemoteModel } from './providers'
import { inOrder, outdated } from './read'

/** Where what is sent to a model goes: this computer, the home network, or further. */
export type RunsAt = 'here' | 'home' | 'elsewhere'
export type OwnKind = 'ollama' | 'lm-studio' | 'llama-cpp' | 'vllm' | 'other'
/** `unknown`: not looked at since Demido started. `moved`: its name led home, and leads to the internet now. */
export type OwnState = 'unknown' | 'ready' | 'silent' | 'refused' | 'strange' | 'moved'
/** What the person says of a model where its server says nothing. `null`: nothing. */
export interface OwnSaid { context_length: number | null; images: boolean | null; thinks: boolean | null }
export interface OwnModel { name: string; facts: RemoteModel; said: OwnSaid; /** The most it could be given room for. */ most_context: number | null }
export interface OwnServer {
  id: string; name: string; address: string; kind: OwnKind; kind_name: string; place: RunsAt; key: KeyFacts | null
  /** What is sent to it goes over the internet in the clear. */
  unencrypted: boolean
  state: OwnState; problem: string | null; models: OwnModel[]; looked_at: number | null; created_at: number
}
/** Where an address leads, before anything is asked there. */
export interface OwnAddress { address: string; place: RunsAt; unencrypted: boolean }
export interface NewOwnServer { name: string | null; address: string; key: string | null; unencrypted_ok: boolean }
/** What is not named stays. An empty key: it needs none any more. */
export interface OwnServerChange { name?: string; address?: string; key?: string; unencrypted_ok?: boolean }

interface State { servers: OwnServer[] | null; error: string | null }
export const useOwnServers = create<State>(() => ({ servers: null, error: null }))

const ALL = '/own-servers'
const one = (id: string) => `${ALL}/${encodeURIComponent(id)}`

export function readOwnServers(): Promise<void> {
  return inOrder(ALL, () => coreGet<OwnServer[]>(ALL), (servers) => useOwnServers.setState({ servers, error: null }), (e) => useOwnServers.setState({ error: e.message }))
}

/** A server as the core just gave it, put in its place: a list still on its way was asked for before. */
function put(server: OwnServer): OwnServer {
  outdated(ALL)
  const was = useOwnServers.getState().servers ?? []
  useOwnServers.setState({ servers: was.some((s) => s.id === server.id) ? was.map((s) => (s.id === server.id ? server : s)) : [...was, server] })
  return server
}

// Each of these throws with the core's own words when it is refused.
export const whereIs = (address: string) => coreSend<OwnAddress>('POST', `${ALL}/where`, { address })
export const addOwnServer = async (server: NewOwnServer) => put(await coreSend<OwnServer>('POST', ALL, server))
export const changeOwnServer = async (id: string, change: OwnServerChange) => put(await coreSend<OwnServer>('PATCH', one(id), change))
export const lookAtOwnServer = async (id: string) => put(await coreSend<OwnServer>('POST', `${one(id)}/look`))
/** `said` takes the place of all that was said of the model before. */
export const changeOwnModel = async (id: string, model: string, change: { chosen?: boolean; said?: OwnSaid }) => put(await coreSend<OwnServer>('PUT', `${one(id)}/models`, { model, ...change }))
export async function removeOwnServer(id: string) {
  await coreSend('DELETE', one(id))
  outdated(ALL)
  useOwnServers.setState((s) => ({ servers: s.servers?.filter((x) => x.id !== id) ?? null }))
}

/** The server a model is on and its name there; `null` for any other model. */
export function ownParts(model: string | null | undefined): { server: string; name: string } | null {
  const [own, server, ...name] = model?.split('/') ?? []
  return own === 'own' && server && name.length ? { server, name: name.join('/') } : null
}
/** The models a session may use on the person's own servers. */
export const ownModels = (servers: OwnServer[] | null): RemoteModel[] => servers?.flatMap((s) => s.models.filter((m) => m.facts.chosen).map((m) => m.facts)) ?? []
/** The server a model is on, as far as it is known. */
export const serverOf = (model: string | null | undefined, servers = useOwnServers.getState().servers) => { const at = ownParts(model); return at ? servers?.find((s) => s.id === at.server) : undefined }

/** Coming back to the window has the servers looked at again, and not more often than this. */
const AGAIN_AFTER_MS = 60_000
let started = false
/** Called once, when a core is found. */
export function startOwnServers() {
  if (started) return
  started = true
  let read = Date.now()
  const again = () => { read = Date.now(); void readOwnServers() }
  again()
  onMissed(again)
  for (const kind of ['added', 'changed', 'removed', 'model', 'looked']) onCoreEvent(`provider.own.${kind}`, again)
  window.addEventListener('focus', () => { if (useOwnServers.getState().servers?.length && Date.now() - read >= AGAIN_AFTER_MS) again() })
}
