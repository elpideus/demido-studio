/* The models a person may pick for work done away from the sessions screen (a schedule, voice mode): those on
   this computer, those on servers of their own, and those chosen through an API. A program such as Claude Code is not among them: its terms
   are for a person's own use, not for runs with nobody there (U23), and it has not been tried in voice mode. */
import { useEffect, useState } from 'react'
import { coreGet } from './core'
import { useLocal } from './local-models'
import { called, nameOf } from './model-names'
import { useOwnServers } from './own-servers'
import { chosenModels, runsOn, useChosenModels, useProviders } from './providers'
import { setting, useSetting } from './settings'

/** `programs`: also Claude Code and OpenCode, for what begins with the person there. */
export function useModelChoices(programs = false): { value: string; label: string; group: string }[] {
  const local = useLocal((s) => s.list?.models) ?? []
  const run = useProviders((s) => s.providers)?.filter((p) => p.kind === 'program').map((p) => p.id) ?? []
  const others = useChosenModels().filter((m) => programs || !run.includes(m.provider))
  // One model can be here twice, packed to two sizes: only then is the size a part of its name.
  const names = local.map((m) => nameOf(m.id).name)
  const twice = (name: string) => names.indexOf(name) !== names.lastIndexOf(name)
  return [
    ...local.map((m, i) => ({ value: m.id, label: `${twice(names[i]!) ? m.id : names[i]}${m.state === 'loaded' ? ', loaded' : ''}`, group: 'On this computer' })),
    ...others.map((m) => ({ value: m.id, label: called(m.id), group: m.server ? `Your server ${m.server}` : `At ${runsOn(m)}` })),
  ]
}

/** The model a new session starts with: nothing is named where the core knows (the one the person chose to begin with,
    `sessions.model`, or one on this computer). With none here and none chosen, the first one the person has elsewhere,
    named, so that it is their choice and not the core's: on a server of their own that answers, else one chosen at a
    provider, else one on a server that did not answer last time. */
export function firstModel(): string | undefined {
  if (useLocal.getState().list?.models.length || firstChosen()) return undefined
  return firstElsewhere()
}
/** The one the person chose to begin with, where it is there now. */
export function firstChosen(): string | undefined {
  const chosen = setting<string>(FIRST_MODEL, '')
  return chosen && (useLocal.getState().list?.models.some((m) => m.id === chosen) || chosenModels(useProviders.getState().providers).some((m) => m.id === chosen)) ? chosen : undefined
}
/** Nobody could answer: no model on this computer, and none chosen elsewhere. False while that is not known yet. */
export function nobodyAnswers(): boolean {
  const here = useLocal.getState().list, { providers } = useProviders.getState()
  return here !== null && here.models.length === 0 && providers !== null && chosenModels(providers).length === 0
}
export const FIRST_MODEL = 'sessions.model'
/** The same, drawn again when it changes. */
export function useFirstChosen(): string | undefined {
  useSetting<string>(FIRST_MODEL, '')
  useLocal((s) => s.list)
  useChosenModels()
  return firstChosen()
}
/** The model a new session would begin with now, as the core says it, and whether it is the one chosen. */
export function useFirstNow(): { model: string | null; chosen: boolean } | null {
  const [now, setNow] = useState<{ model: string | null; chosen: boolean } | null>(null)
  const chosen = useSetting<string>(FIRST_MODEL, ''), here = useLocal((s) => s.list)
  useEffect(() => {
    let on = true
    // The choice is on its way to the core when it changes here: asked a moment after.
    const soon = setTimeout(() => coreGet<{ model: string | null; chosen: boolean }>('/models/first').then((f) => { if (on) setNow(f) }, () => { if (on) setNow(null) }), 300)
    return () => { on = false; clearTimeout(soon) }
  }, [chosen, here])
  return now
}
export function firstElsewhere(): string | undefined {
  const all = chosenModels(useProviders.getState().providers)
  const off = new Set(useOwnServers.getState().servers?.filter((s) => s.state !== 'ready' && s.state !== 'unknown').flatMap((s) => s.models.map((m) => m.facts.id)))
  return (all.find((m) => !off.has(m.id)) ?? all[0])?.id
}
