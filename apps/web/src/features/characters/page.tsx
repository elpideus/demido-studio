/* One character: who it is, what it is told, how it answers, and what was said with it. */
import { useState } from 'react'
import { useNavigate } from 'react-router'
import { AudioLines, Copy, Download, MessageSquare, Pencil, Trash2 } from 'lucide-react'
import { fileOf, pictureOf, type Character } from '@/data/characters'
import { useReal } from '@/data/real-sessions'
import { goesTo } from '@/features/sessions/controls'
import { Inside, Part } from '@/features/tools/part'
import { Button, Icon, type MenuEntry } from '@/ui'
import { count, longTime, shortTime } from '@/ui/format'
import { Face, Fact, FactList, Fold, List, Row } from '@/ui/list'
import { Main, useScreen } from '@/ui/screen'
import { HowItAnswers, useKeeping } from './answers'
import { MOST } from './editor'
import { ItsTools } from './tools'

/** What can be done with a character, wherever it is asked for. */
export interface Acts { talk: (c: Character) => void; aloud: (c: Character) => void; change: (c: Character) => void; copy: (c: Character) => void; remove: (c: Character) => void }

/** Its file, downloaded: a character card (DECISIONS E9). */
export function saveFile(c: Character) {
  const a = document.createElement('a')
  a.href = fileOf(c)
  a.download = ''
  document.body.append(a)
  a.click()
  a.remove()
}

export const menuOf = (c: Character, acts: Acts): MenuEntry[] => [
  { label: 'Talk with it', lead: <Icon icon={MessageSquare} size="sm" />, onSelect: () => acts.talk(c) },
  { label: 'Talk aloud', lead: <Icon icon={AudioLines} size="sm" />, onSelect: () => acts.aloud(c) },
  { kind: 'sep' },
  { label: 'Change…', lead: <Icon icon={Pencil} size="sm" />, onSelect: () => acts.change(c) },
  { label: 'Make a copy…', lead: <Icon icon={Copy} size="sm" />, onSelect: () => acts.copy(c) },
  { label: 'Save as a file', lead: <Icon icon={Download} size="sm" />, onSelect: () => saveFile(c) },
  { kind: 'sep' },
  { label: 'Delete…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => acts.remove(c) },
]

/** The sessions that are set to it, the last used first. `null` until they are read. */
function useSessionsWith(id: string) {
  const list = useReal((s) => s.list)
  return list && list.filter((s) => s.character_id === id).sort((a, b) => b.updated_at - a.updated_at)
}

const FEW = 5
export function CharacterPage({ character: c, acts }: { character: Character; acts: Acts }) {
  const navigate = useNavigate()
  const narrow = useScreen().size === 'narrow'
  const sessions = useSessionsWith(c.id)
  const [all, setAll] = useState(false)
  const { value, change } = useKeeping(c)
  const shown = all ? sessions : sessions?.slice(0, FEW)
  return (
    <Main title={c.name} menu={menuOf(c, acts)} actions={<>
      <Button size="sm" aria-label="Talk aloud" onClick={() => acts.aloud(c)}><Icon icon={AudioLines} size="sm" />{narrow ? null : 'Talk aloud'}</Button>
      <Button size="sm" variant="primary" onClick={() => acts.talk(c)}><Icon icon={MessageSquare} size="sm" />Talk with it</Button>
    </>}>
      <Inside>
        <div className="chr-start">
          <Face size="xl" name={c.name} seed={c.id} picture={pictureOf(c)} />
          <p className="chr-about" dir="auto" data-none={c.about ? undefined : ''}>{c.about || 'It does not say what it is for.'}</p>
        </div>
        <Part title="What it is told" end={<Button size="sm" onClick={() => acts.change(c)}>Change…</Button>}>
          {c.instructions ? <div className="d-card chr-told" tabIndex={0} role="region" aria-label="What it is told"><p dir="auto">{c.instructions}</p></div> : <p className="part__note">Nothing yet: it has only its name. Tell it who it is and how to answer.</p>}
        </Part>
        {(c.greeting || c.starters.length > 0) && (
          <Part title="How a session with it begins" end={<Button size="sm" onClick={() => acts.change(c)}>Change…</Button>}>
            <div className="d-card chr-first">
              {c.greeting && <p dir="auto">{c.greeting}</p>}
              {c.starters.length > 0 && <ul aria-label="What you can begin with">{c.starters.map((s) => <li key={s} dir="auto">{s}</li>)}</ul>}
            </div>
          </Part>
        )}
        <Part title="How it answers" note="A session that has begun keeps its own model. A new one takes what is set here."><HowItAnswers value={value} onChange={change} /></Part>
        <Part title="What it may use" note="Never more than your settings allow. A program such as Claude Code, as its model, keeps tools of its own."><ItsTools value={value.tools} onChange={(tools) => change({ tools })} /></Part>
        {sessions && sessions.length > 0 && (
          <Part title="Sessions with it" end={sessions.length > FEW && <Button size="sm" onClick={() => setAll(!all)}>{all ? 'Show the last' : `Show all ${count(sessions.length)}`}</Button>}>
            <div className="d-settings chr-talks"><List label="Sessions with it">
              {shown!.map((s) => <Row key={s.id} title={s.title} opens={false} lead={<Icon icon={MessageSquare} />} sub={s.last?.text || undefined} end={<time dateTime={new Date(s.updated_at).toISOString()} title={longTime(s.updated_at)}>{shortTime(s.updated_at)}</time>} onSelect={() => navigate(`/sessions/${s.id}`)} />)}
            </List></div>
          </Part>
        )}
      </Inside>
    </Main>
  )
}

export function CharacterDetails({ character: c }: { character: Character }) {
  const sessions = useSessionsWith(c.id)
  return (
    <>
      <Fold id="characters.facts" title="Facts">
        <FactList>
          <Fact name="Sessions">{sessions ? count(sessions.length) : '…'}</Fact>
          {sessions?.[0] && <Fact name="Last" title={longTime(sessions[0].updated_at)}>{shortTime(sessions[0].updated_at)}</Fact>}
          <Fact name="Instructions">{`${count(c.instructions.length)} of ${count(MOST)} letters`}</Fact>
          <Fact name="Made" title={longTime(c.created_at)}>{shortTime(c.created_at)}</Fact>
          {c.updated_at !== c.created_at && <Fact name="Changed" title={longTime(c.updated_at)}>{shortTime(c.updated_at)}</Fact>}
        </FactList>
      </Fold>
      <Fold id="characters.where" title="Where it answers">
        <p className="chr-note">{c.model ? `${goesTo(c.model)}.` : 'Where the model of the session is: it has none of its own.'}</p>
      </Fold>
      <Fold id="characters.file" title="As a file">
        <p className="chr-note">A character card, which other chat apps read too. It holds the picture and what it is told, and no talks.</p>
        <div><Button size="sm" onClick={() => saveFile(c)}><Icon icon={Download} size="sm" />Save as a file</Button></div>
      </Fold>
    </>
  )
}
