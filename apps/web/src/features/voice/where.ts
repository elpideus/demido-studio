/* A model in words, for the screens where one is chosen away from a session (Voice, Characters, Schedules): the name a person
   knows it by, whether it is still there, and what becomes of what is said to it. */
import { useLocal } from '@/data/local-models'
import { firstElsewhere } from '@/data/model-choices'
import { ownModels, ownParts, serverOf, useOwnServers } from '@/data/own-servers'
import { leavesHome, modelName, useProviders } from '@/data/providers'
import { useSetting } from '@/data/settings'
import { nameOf } from '@/features/models/words'
import { byProgram, elsewhere } from '@/features/sessions/controls'

/** A name made of a provider's id, for a model whose name is not known: "claude-sonnet-5-6" is "Claude Sonnet 5.6". */
function spelled(id: string): string {
  const words = id.slice(id.lastIndexOf('/') + 1).replace(/(?<=-\d{1,2})-(?=\d{1,2}(-|$))/g, '.').split('-')
  return words.map((w) => (/^[^\Waeiouy\d_]+$/i.test(w) ? w.toUpperCase() : w.charAt(0).toUpperCase() + w.slice(1))).join(' ')
}

/** A model by its name, never by its id: that is only for the core. */
export function called(model: string): string {
  if (!model.includes('/')) return nameOf(model).name
  const name = modelName(model)
  return name === model.slice(model.indexOf('/') + 1) && !ownParts(model) ? spelled(name) : name
}
/** The same, drawn again when the providers or the person's servers are read. */
export function useCalled(): (model: string) => string {
  useProviders((s) => s.providers)
  useOwnServers((s) => s.servers)
  return called
}

/** Whether a model that was chosen is there no longer: not on this computer, or not among those chosen at its provider or server.
    The core then refuses to ask it. False while that is not known. */
export function useGone(model: string | null | undefined): boolean {
  const here = useLocal((s) => s.list?.models)
  const providers = useProviders((s) => s.providers)
  const servers = useOwnServers((s) => s.servers)
  if (!model) return false
  const lacks = (all: { id: string }[] | null | undefined) => Boolean(all && !all.some((m) => m.id === model))
  if (!model.includes('/')) return lacks(here)
  return ownParts(model) ? lacks(servers && ownModels(servers)) : lacks(providers?.flatMap((p) => p.chosen))
}

/** Where the words of a talk go, in a sentence. The sound never leaves: only what was said, as text. `null`: a model on this
    computer, which the core picks. `out`: the words leave the home. */
export function wordsGo(model: string | null, web: boolean): { text: string; out: boolean } {
  const at = elsewhere(model), name = model ? called(model) : 'A model'
  const looks = web ? ' If it looks something up on the web, what it searches for goes there.' : ''
  if (!model || !at) return { out: false, text: `${name} answers on this computer, so what you say stays here.${looks}` }
  if (byProgram(model)) return { out: true, text: `Your words, as text and not as sound, are given to ${at} on this computer, which sends them to the provider it is signed in to.` }
  if (leavesHome(model)) return { out: true, text: `Your words, as text and not as sound, are sent to ${at}, where ${name} answers.` }
  if (serverOf(model)?.place === 'here') return { out: false, text: `${name} answers on your server “${at}”, on this computer, so what you say stays here.${looks}` }
  return { out: false, text: `Your words, as text and not as sound, go to ${name} on your server “${at}”, and stay on your home network.${looks}` }
}
/** Whether a model may look something up on the web while it answers. */
export function useWeb(): boolean {
  const tools = useSetting<boolean>('tools.use', true)
  return useSetting<boolean>('web.use', true) && tools
}

/** Which model answers a new talk. `model`: its id, `null` for one on this computer that the core picks when the talk begins.
    `ask`: what the core is asked for. `none`: there is no model anywhere. */
export interface Answers { model: string | null; ask?: string; none?: boolean }
/** The one chosen in Voice; else one that is loaded, or that the core picks, on this computer; else the first the person has
    elsewhere. `null` while the models are read. */
export function useAnswers(): Answers | null {
  const chosen = useSetting<string>('voice.model', '')
  const here = useLocal((s) => s.list?.models), failed = useLocal((s) => s.error !== null)
  useProviders((s) => s.providers)
  useOwnServers((s) => s.servers)
  if (chosen) return { model: chosen, ask: chosen }
  // The list could not be read: the core knows what it has, and says so if it has none.
  if (!here) return failed ? { model: null } : null
  if (here.length) return { model: here.find((m) => m.state === 'loaded')?.id ?? null }
  const first = firstElsewhere()
  return first ? { model: first, ask: first } : { model: null, none: true }
}
