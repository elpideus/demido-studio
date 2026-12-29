/* What a session works with, and the menus that change it: the model, how much it may do before it asks, how long it thinks,
   who it is, who does the tasks given away. The message box and the details show the same, each its own way. */
import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { Globe, Server, UserRound } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { showSettings } from '@/app/settings-at'
import { useCharacters, type Character } from '@/data/characters'
import { LEVELS } from '@/data/levels'
import { useLocal, type LocalModel } from '@/data/local-models'
import { ownParts, serverOf, useOwnServers } from '@/data/own-servers'
import { leavesHome, runsOn, useChosenModels, useProviders } from '@/data/providers'
import { agentRoster, changeSession, type AgentMember, type Level, type SessionDetail } from '@/data/real-sessions'
import { Glyph, Icon, type MenuEntry } from '@/ui'
import { shortSize } from '@/ui/format'

/** What a session's model runs at, by name: a provider, or a server of the person's own. `null` for a model Demido runs. */
export function elsewhere(model: string | null | undefined): string | null {
  if (!model || !model.includes('/')) return null
  const id = model.split('/')[0]
  const own = ownParts(model)
  if (own) return serverOf(model)?.name ?? own.server
  return useProviders.getState().providers?.find((p) => p.id === id)?.name ?? id
}
/** The same, drawn again when that name changes. */
export function useElsewhere(model: string | null | undefined): string | null {
  useOwnServers(() => elsewhere(model))
  return useProviders(() => elsewhere(model))
}
/** Where what is written to a session's model goes, in a line. `what`: what else it is given, for work with nobody there. */
export function goesTo(model: string, what = 'what you write'): string {
  const at = elsewhere(model)
  if (!at) return 'Runs on this computer'
  if (leavesHome(model)) return `Runs at ${at}: ${what} is sent there`
  return serverOf(model)?.place === 'here' ? `Runs on your server “${at}”, on this computer` : `Runs on your server “${at}”: ${what} stays on your home network`
}
/** Whether a session's model is run by a program on this computer (Claude Code, OpenCode). */
export const byProgram = (model: string | null | undefined): boolean => Boolean(model && ['claude-code/', 'opencode/'].some((p) => model.startsWith(p)))

const capital = (s: string) => s.charAt(0).toLocaleUpperCase() + s.slice(1)
const THINKS: Record<string, string> = { on: 'Thinks', minimal: 'Thinks very little', low: 'Thinks a little', medium: 'Thinks', high: 'Thinks a lot', xhigh: 'Thinks very long', max: 'Thinks as long as it can' }

interface One { label: string; items: MenuEntry[]; set?: boolean }
export interface Controls {
  /** The model is a program of this computer, with a conversation and tools of its own. */
  program: boolean
  /** `icon`: its sign, for a model Demido does not run. `goes`: where what is written to it goes. */
  model: One & { at: string | null; goes: string; icon?: LucideIcon; sign: string; state?: LocalModel['state']; local?: LocalModel; account?: One; /** Why it cannot answer: it is not there any more. */ gone?: string }
  level?: One & { value: Level; icon: LucideIcon; text: string }
  /** `said`: in words that stand alone. */
  thinking?: One & { said: string }
  character?: One & { is: Character | null }
  agents?: One
}

// Who the tasks of a plan may be given to: asked for once, for all the sessions of a window.
let roster: Promise<AgentMember[]> | null = null

export function useControls({ session, thinking_choices }: SessionDetail): Controls {
  const { id } = session
  const known = useLocal((s) => s.list?.models)
  const models = known ?? []
  const providers = useProviders((s) => s.providers)
  const servers = useOwnServers((s) => s.servers)
  const remote = useChosenModels()
  const characters = useCharacters((s) => s.list)
  const navigate = useNavigate()
  const [members, setMembers] = useState<AgentMember[]>([])
  useEffect(() => {
    let alive = true
    roster ??= agentRoster().catch(() => { roster = null; return [] })
    void roster.then((all) => { if (alive) setMembers(all) })
    return () => { alive = false }
  }, [])
  useEffect(() => () => { roster = null }, [])

  const theirs = remote.find((r) => r.id === session.model)
  const local = models.find((m) => m.id === session.model)
  const at = elsewhere(session.model)
  const program = byProgram(session.model)
  const own = !session.schedule_id
  const onOwn = ownParts(session.model)
  const server = onOwn ? servers?.find((s) => s.id === onOwn.server) : undefined
  const gone = onOwn ? (!servers ? undefined
    : !server ? 'The server it is on is not in Demido any more. Choose another model.'
      : server.problem ?? (theirs ? undefined : `“${server.name}” does not offer it any more. Choose another model.`))
    : at ? (providers && !providers.some((p) => p.id === session.model.split('/')[0]) ? 'Its provider is not set up any more. Choose another model.' : undefined)
    : known && !local ? 'It is not on this computer any more. Choose another model.' : undefined
  const change = (what: Parameters<typeof changeSession>[1]) => () => void changeSession(id, what)
  // The accounts at its model's provider: with more than one, the session picks which it goes through.
  const accounts = (at && !onOwn && providers?.find((p) => p.id === session.model.split('/')[0])?.accounts) || []
  const inUse = accounts.find((a) => a.id === session.account) ?? accounts.find((a) => a.is_default)
  const account = accounts.length > 1 ? { label: inUse?.label ?? '', items: accounts.map((a): MenuEntry => ({ label: a.label, hint: a.is_default ? 'default' : undefined, checked: a.id === inUse?.id, onSelect: change({ account: a.id }) })) } : undefined
  const mine = remote.filter((r) => r.server), sold = remote.filter((r) => !r.server)
  const sign = (state?: LocalModel['state']) => (state === 'loaded' ? 'model-loaded' : state === 'loading' ? 'model-loading' : 'model-unloaded')

  const level = session.permission ?? 'balanced'
  // A model that always thinks cannot be told not to: "off" asks for the least. A program has a way of its own.
  const least = program ? 'Its own way' : theirs?.always_thinks ? 'Least' : 'Off'
  const think = session.thinking === 'off' ? least : capital(session.thinking)
  const character = characters?.find((c) => c.id === session.character_id) ?? null

  return {
    program,
    model: {
      at, local, account, gone, goes: goesTo(session.model), icon: onOwn ? Server : at ? Globe : undefined, state: local?.state, sign: sign(local?.state),
      label: theirs?.name ?? session.model.split('/').at(-1) ?? session.model,
      items: [
        ...(models.length ? [{ kind: 'label' as const, label: 'On this computer' }] : []),
        ...models.map((m): MenuEntry => ({ label: m.id, hint: shortSize(m.size), lead: <Glyph name={sign(m.state)} busy={m.state === 'loading'} tone={m.state === 'loaded' ? 'live' : undefined} />, checked: m.id === session.model, onSelect: change({ model: m.id }) })),
        ...(mine.length ? [{ kind: 'label' as const, label: 'On your own servers' }] : []),
        ...mine.map((r): MenuEntry => ({ label: r.name, hint: `${runsOn(r)}${r.place === 'elsewhere' ? ' · leaves your home' : ''}`, lead: <Icon icon={Server} size="sm" />, checked: r.id === session.model, onSelect: change({ model: r.id }) })),
        ...(sold.length ? [{ kind: 'label' as const, label: 'Elsewhere' }] : []),
        ...sold.map((r): MenuEntry => ({ label: r.name, hint: `${runsOn(r)}${r.free ? ' · free' : ''}`, lead: <Icon icon={Globe} size="sm" />, checked: r.id === session.model, onSelect: change({ model: r.id }) })),
        ...(account ? [{ kind: 'sep' as const }, { kind: 'more' as const, label: 'Account', hint: account.label, items: account.items }] : []),
        { kind: 'sep' },
        { label: 'Models…', onSelect: () => navigate('/models') },
      ],
    },
    level: own ? {
      value: level, label: LEVELS[level].label, text: LEVELS[level].text, icon: LEVELS[level].icon,
      items: (Object.keys(LEVELS) as Level[]).map((l) => ({ label: LEVELS[l].label, hint: LEVELS[l].hint, lead: <Icon icon={LEVELS[l].icon} size="sm" />, checked: l === level, onSelect: change({ permission: l }) })),
    } : undefined,
    thinking: thinking_choices?.length ? {
      label: think, set: session.thinking !== 'off',
      said: session.thinking === 'off' ? (program ? 'Thinks its own way' : theirs?.always_thinks ? 'Thinks the least' : 'No thinking') : THINKS[session.thinking] ?? `Thinks: ${session.thinking}`,
      items: [{ label: least, checked: session.thinking === 'off', onSelect: change({ thinking: 'off' }) }, ...thinking_choices.map((c) => ({ label: capital(c), checked: session.thinking === c, onSelect: change({ thinking: c }) }))],
    } : undefined,
    character: own ? {
      is: character, set: Boolean(character), label: character?.name ?? 'None',
      items: [
        { label: 'None', checked: !character, onSelect: change({ character: '' }) },
        ...(characters ?? []).map((c) => ({ label: c.name, hint: c.about ? c.about.slice(0, 40) : undefined, checked: c.id === character?.id, onSelect: change({ character: c.id }) })),
        { kind: 'sep' },
        { label: characters?.length ? 'Characters…' : 'Make a character…', lead: <Icon icon={UserRound} size="sm" />, onSelect: () => navigate('/characters') },
      ],
    } : undefined,
    // The model for this session's tasks done apart (DECISIONS O18, O20).
    agents: own && !program && members.length > 1 ? {
      set: Boolean(session.agent_model), label: session.agent_model ?? 'Chosen for each task',
      items: [
        { kind: 'label', label: 'Tasks done apart' },
        { label: 'Chosen for each task', checked: !session.agent_model, onSelect: change({ agent_model: '' }) },
        ...members.map((m) => ({ label: m.id, hint: m.label.split('.')[0], checked: m.id === session.agent_model, onSelect: change({ agent_model: m.id }) })),
        { kind: 'sep' },
        { label: 'Agents in Settings…', onSelect: () => showSettings(navigate, 'agents') },
      ],
    } : undefined,
  }
}
