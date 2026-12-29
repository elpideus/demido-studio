/* A model in words, for the screens where one is chosen away from a session (Voice, Characters, Schedules): whether it is
   still there, and what becomes of what is said to it. */
import { useLocal } from '@/data/local-models'
import { firstElsewhere, useFirstChosen } from '@/data/model-choices'
import { called } from '@/data/model-names'
import { ownModels, ownParts, serverOf, useOwnServers } from '@/data/own-servers'
import { leavesHome, useProviders } from '@/data/providers'
import { useSetting } from '@/data/settings'
import { byProgram, elsewhere } from '@/features/sessions/controls'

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
/** The one chosen in Voice; else the one new sessions begin with (not a program: those were not tried in a talk); else one
    that is loaded, or that the core picks, on this computer; else the first the person has elsewhere. `null` while the
    models are read. */
export function useAnswers(): Answers | null {
  const inVoice = useSetting<string>('voice.model', ''), usual = useFirstChosen()
  const chosen = inVoice || (usual && !byProgram(usual) ? usual : '')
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
