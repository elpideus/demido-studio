/* Characters (DECISIONS E), kept by the core: a name, a picture, a way of behaving and a model. A session begun with one is told
   its instructions after Demido's own, as the person's, and answers with its model, thinking and temperature where it has them.
   Left: all of them. Middle: the one that is open. The address says which: `/characters/<id>`. */
import { useEffect, useRef, useState } from 'react'
import { useNavigate, useParams } from 'react-router'
import { Plus, SearchX, Upload, UserRound } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { deleteCharacter, importCharacter, pictureOf, readCharacters, useCharacters, watchCharacters, type Character } from '@/data/characters'
import { answers } from '@/data/find'
import { newSession } from '@/data/real-sessions'
import { toast } from '@/data/toasts'
import { FromTop, Inside, OnlyNarrow, StayInList } from '@/features/tools/part'
import { useCalled } from '@/features/voice/where'
import { Button, Dialog, Empty, Icon, Signal, Skeleton, Tip } from '@/ui'
import { Face, Find, List, Row, Some } from '@/ui/list'
import { Main, Screen, Side } from '@/ui/screen'
import { useSearched } from '@/ui/searched'
import { Editor, type Writing } from './editor'
import { CharacterDetails, CharacterPage, menuOf, saveFile, type Acts } from './page'
import './characters.css'

export function Characters() {
  const go = useNavigate()
  const list = useCharacters((s) => s.list)
  const error = useCharacters((s) => s.error)
  useEffect(() => watchCharacters(), [])
  const called = useCalled()
  const asked = useParams()['*'] ?? ''
  const [q, setQ] = useSearched()
  const [writing, setWriting] = useState<Writing | null>(null)
  const [deleting, setDeleting] = useState<Character | null>(null)
  const needle = q.trim()
  const shown = list?.filter((c) => !needle || answers(needle, c.name, `${c.about} ${c.instructions} ${c.model ? `${called(c.model)} ${c.model}` : ''}`)) ?? []
  const open = asked ? list?.find((c) => c.id === asked) : shown[0] ?? list?.[0]
  const show = (c: Character) => go(`/characters/${c.id}`)

  const acts: Acts = {
    talk: (c) => void newSession(undefined, c.id).then((id) => { if (id) go(`/sessions/${id}`) }),
    aloud: (c) => go(`/voice/talk?character=${encodeURIComponent(c.id)}`),
    change: (c) => setWriting({ change: c }),
    copy: (c) => setWriting({ copy: c }),
    remove: setDeleting,
  }
  const remove = (c: Character) => {
    setDeleting(null)
    deleteCharacter(c.id).then(async () => {
      await readCharacters()
      if (c.id === asked) go('/characters', { replace: true })
      toast(`${c.name} is deleted.`)
    }, (e: Error) => toast(`${c.name} is not deleted. ${e.message}`, undefined, 'task-failed'))
  }
  const file = useRef<HTMLInputElement>(null)
  const bringIn = async (files: File[]) => {
    let last: Character | null = null
    for (const f of files) {
      try {
        const { character, notes } = await importCharacter(f)
        last = character
        toast(`${character.name} is brought in.${notes.length ? ` ${notes.join(' ')}` : ''}`, undefined, 'task-done')
      } catch (e) { toast(`${f.name} was not brought in. ${(e as Error).message}`, undefined, 'task-failed') }
    }
    if (!last) return
    await readCharacters()
    setQ('')
    show(last)
  }

  const make = () => setWriting({ new: true })
  // What stands where a character would: beside the list, or in its place where one column shows at a time.
  const blank = error && !list ? <Signal level="caution" actions={<Button size="sm" onClick={() => void readCharacters()}>Try again</Button>}>The characters could not be read. {error}</Signal>
    : !list ? <Skeleton rows={5} lead />
    : list.length ? <Empty icon={SearchX} title="This character is not here now" text="It may have been deleted. What was said with it is still in its sessions." action={<Button onClick={() => go('/characters')}>See the others</Button>} />
    : <Empty icon={UserRound} title="Someone to talk with" text="Give one a name, and say who it is and how it should answer: a tutor, an editor, someone in a story. Characters made in other chat apps can be brought in from their files." action={<><Button variant="primary" onClick={make}><Icon icon={Plus} />New character</Button> <Button onClick={() => file.current?.click()}><Icon icon={Upload} />Bring one in…</Button></>} />
  return (
    <Screen name="characters" place={asked || undefined} start={asked ? 'main' : 'list'} details={open && <CharacterDetails character={open} />}>
      <Side icon={UserRound} title="Characters"
        actions={<>
          <Tip label="New character" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="New character" onClick={make}><Icon icon={Plus} /></Button></Tip>
          <Tip label="Bring one in from a file" side="bottom"><Button variant="ghost" size="sm" iconOnly aria-label="Bring one in from a file" onClick={() => file.current?.click()}><Icon icon={Upload} /></Button></Tip>
        </>}
        find={list && list.length > 0 && <Find value={q} onChange={setQ} label="Search characters" onEnter={() => { if (needle && shown[0]) show(shown[0]) }} />}>
        {!list && !error && <Skeleton rows={5} lead />}
        {(list ? !list.length : error) && <OnlyNarrow>{blank}</OnlyNarrow>}
        {list && list.length > 0 && (
          <List label="Characters">
            <FromTop words={needle} /><StayInList left={list.length} />
            <Some of={shown} open={(c) => c.id === open?.id}>{(c) => (
              <Row key={c.id} name={c.name} title={c.name} sub={c.about || c.instructions.split('\n')[0] || 'Only a name yet'} lead={<Face name={c.name} seed={c.id} picture={pictureOf(c)} />} current={open?.id === c.id} onSelect={() => show(c)} menu={menuOf(c, acts)} />
            )}</Some>
            {!shown.length && <Empty compact icon={SearchX} title={`No character answers to “${needle}”`} text="Their names, what they are for, what they are told and their models are searched." action={<Button size="sm" onClick={() => setQ('')}>Show all of them</Button>} />}
          </List>
        )}
        <input ref={file} type="file" multiple accept=".png,.json,image/png,application/json" hidden onChange={(e) => { const all = [...(e.target.files ?? [])]; e.target.value = ''; if (all.length) void bringIn(all) }} />
      </Side>
      {open ? <CharacterPage key={open.id} character={open} acts={acts} /> : <Main><Inside>{blank}</Inside></Main>}
      {writing && <Editor writing={writing} onClose={() => setWriting(null)} onDone={(c) => { setWriting(null); if (!('change' in writing)) { setQ(''); show(c) } }} />}
      {deleting && <Dialog open onOpenChange={(o) => !o && setDeleting(null)} title={`Delete ${deleting.name}?`} text="Sessions set to it stay, with everything said in them, and are set to none. Save it as a file first if you may want it back."
        actions={<><Button variant="ghost" onClick={() => saveFile(deleting)}>Save as a file</Button><Button onClick={() => setDeleting(null)}>Keep it</Button><Button variant="danger" onClick={() => remove(deleting)}>Delete</Button></>} />}
    </Screen>
  )
}

export const feature: Feature = { id: 'characters', title: 'Characters', icon: UserRound, group: 'library', order: 2, path: 'characters', Page: Characters }
