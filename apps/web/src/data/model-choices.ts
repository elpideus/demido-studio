/* The models a person may pick for work done away from the sessions screen (a schedule, voice mode): those on
   this computer, those on servers of their own, and those chosen through an API. A program such as Claude Code is not among them: its terms
   are for a person's own use, not for runs with nobody there (U23), and it has not been tried in voice mode. */
import { useLocal } from './local-models'
import { useOwnServers } from './own-servers'
import { chosenModels, runsOn, useChosenModels, useProviders } from './providers'

export function useModelChoices(): { value: string; label: string }[] {
  const local = useLocal((s) => s.list?.models) ?? []
  const programs = useProviders((s) => s.providers)?.filter((p) => p.kind === 'program').map((p) => p.id) ?? []
  const others = useChosenModels().filter((m) => !programs.includes(m.provider))
  return [...local.map((m) => ({ value: m.id, label: m.state === 'loaded' ? `${m.id}, loaded` : m.id })), ...others.map((m) => ({ value: m.id, label: m.server ? `${m.name}, on ${m.server}` : `${m.name}, through ${m.provider}` }))]
}

/** The model a new session starts with: the core picks one on this computer. With none here, the first one
    the person has elsewhere, named, so that it is their choice and not the core's: on a server of their own that
    answers, else one chosen at a provider, else one on a server that did not answer last time. */
export function firstModel(): string | undefined {
  if (useLocal.getState().list?.models.length) return undefined
  return firstElsewhere()
}
export function firstElsewhere(): string | undefined {
  const all = chosenModels(useProviders.getState().providers)
  const off = new Set(useOwnServers.getState().servers?.filter((s) => s.state !== 'ready' && s.state !== 'unknown').flatMap((s) => s.models.map((m) => m.facts.id)))
  return (all.find((m) => !off.has(m.id)) ?? all[0])?.id
}
