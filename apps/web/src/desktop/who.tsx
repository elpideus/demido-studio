/* Who answers: the model of the talk with Demido that is open, or of the next one, beside the box to ask in (DECISIONS I48).
   The same choice as in a session, with where it runs, and with the one step further: to begin everything new with it. */
import type { RefObject } from 'react'
import { Box, ChevronDown, Globe, Pin, Server } from 'lucide-react'
import { readsThings } from '@/data/about'
import { useTalk } from '@/data/desk'
import { useLocal } from '@/data/local-models'
import { FIRST_MODEL, firstModel, useFirstChosen, useModelChoices } from '@/data/model-choices'
import { useCalled } from '@/data/model-names'
import { ownParts } from '@/data/own-servers'
import { whatItCosts } from '@/data/providers'
import { changeSession, useReal } from '@/data/real-sessions'
import { setSetting } from '@/data/settings'
import { useAskModel } from '@/features/sessions/ask-beside'
import { goesTo, useElsewhere } from '@/features/sessions/controls'
import { Icon, Menu, Tip, type MenuEntry } from '@/ui'

const signOf = (model: string) => (ownParts(model) ? Server : model.includes('/') ? Globe : Box)

/** `box`: where the person writes, which has the keyboard again after a choice. */
export function Who({ box, onOpenChange }: { box: RefObject<HTMLElement | null>; onOpenChange?: (open: boolean) => void }) {
  // A question about what is in front begins a talk of its own, with a model that reads things.
  const along = useTalk((s) => s.along !== null)
  const session = useTalk((s) => (along ? null : s.session))
  const next = useTalk((s) => s.model)
  const inTalk = useReal((s) => (session ? s.list?.find((x) => x.id === session)?.model : undefined))
  const first = useFirstChosen()
  const loaded = useLocal((s) => s.list?.models.find((m) => m.state === 'loaded')?.id)
  const [, reader] = useAskModel()
  const choices = useModelChoices(true).filter((c) => !along || readsThings(c.value))
  const called = useCalled()
  const now = session ? inTalk : along ? (next && readsThings(next) ? next : reader) : next ?? first ?? loaded ?? firstModel()
  useElsewhere(now)
  if (!choices.length || (session && !inTalk)) return null
  const choose = (model: string) => (session ? void changeSession(session, { model }) : useTalk.setState({ model }))
  const groups = [...new Set(choices.map((c) => c.group))]
  const items: MenuEntry[] = [
    ...groups.flatMap((g): MenuEntry[] => [
      { kind: 'label', label: g },
      ...choices.filter((c) => c.group === g).map((c): MenuEntry => ({ label: c.label, hint: whatItCosts(c.value), lead: <Icon icon={signOf(c.value)} size="sm" />, checked: c.value === now, onSelect: () => choose(c.value) })),
    ]),
    ...(now ? [{ kind: 'sep' as const }, { label: 'Begin everything new with it', lead: <Icon icon={Pin} size="sm" />, checked: now === first, onSelect: () => setSetting(FIRST_MODEL, now === first ? '' : now) }] : []),
  ]
  const name = now ? called(now) : 'One on this computer'
  return (
    <Tip label={now ? `${goesTo(now)}. Choose who answers` : 'Demido takes one on this computer. Choose who answers'}>
      <span className="me-who">
        <Menu side="top" align="end" items={items} then={box} onOpenChange={onOpenChange} trigger={
          <button type="button" className="me-who__now" aria-label={`Who answers: ${name}`}><Icon icon={now ? signOf(now) : Box} size="sm" /><span>{name}</span><Icon icon={ChevronDown} size="sm" /></button>
        } />
      </span>
    </Tip>
  )
}
