/* A skill that is open in Tools (DECISIONS C17, C28): what it is for, what a model is given, the files and the programs that
   came with it, and what it says of itself. All of it is its maker's words. And how skills are brought in: a file, a folder
   or an archive, looked at before anything is kept. */
import { useEffect, useRef, useState } from 'react'
import { Copy, FileText, FolderOpen, Image as Picture, PenLine, SquareTerminal, Trash2 } from 'lucide-react'
import { coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Signal, Skeleton, Toggle, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { longTime, moment, plural, shortSize } from '@/ui/format'
import { Fact, FactList, List, Row, Some } from '@/ui/list'
import { Main } from '@/ui/screen'
import { asBase64, begin, Field, useSending } from './dialogs'
import { at, SKILLS, skillFile, why, type LeftOut, type Skill } from './kept'
import { flipEntry, Left, Start, type Gate } from './pages'
import { Inside, Part } from './part'

export const menuOfSkill = (skill: Skill, gate: Gate): MenuEntry[] => [
  ...flipEntry(gate),
  { label: 'Change its text…', lead: <Icon icon={PenLine} />, onSelect: () => begin({ what: 'skill', skill }) },
  { label: 'Copy its text', lead: <Icon icon={Copy} />, onSelect: () => void copyText(skill.text) },
  { kind: 'sep' },
  { label: 'Remove…', lead: <Icon icon={Trash2} />, danger: true, onSelect: () => begin({ what: 'remove', name: skill.name, text: skill.files?.length ? 'Models are no longer offered it. Its text and its files are deleted from Demido.' : 'Models are no longer offered it. Its text is deleted from Demido.', path: at(SKILLS, skill.name) }) },
]

/** Whether a file is a program, as the core decides it (`skills.rs`). */
export const isProgram = (path: string) => /\.(py|sh|bash|js|mjs|cjs|ts|mts|rb|pl|php|r|lua|ps1)$/i.test(path) || (path.startsWith('scripts/') && !path.split('/').at(-1)!.includes('.'))
const isPicture = (path: string) => /\.(png|jpe?g|gif|webp)$/i.test(path)

export function SkillPage({ skill, gate }: { skill: Skill; gate: Gate }) {
  const files = skill.files ?? []
  const programs = files.filter((f) => isProgram(f.path)).length
  return (
    <Main title={skill.name} sub={['A skill', skill.version && `version ${skill.version}`, skill.author && `by ${skill.author}`].filter(Boolean).join(', ')} menu={menuOfSkill(skill, gate)} actions={<Button size="sm" onClick={() => begin({ what: 'skill', skill })}><Icon icon={PenLine} size="sm" />Change…</Button>}>
      <Inside>
        <Start about={skill.description || 'It does not say what it is for, so a model has only its name to choose it by.'} gate={gate} />
        <Part title="What a model is given" note="As someone else’s words, which cannot give it orders.">
          <pre className="d-code tools__text" tabIndex={0} aria-label="Its text" dir="auto">{skill.text || 'Nothing: it has no text.'}</pre>
        </Part>
        {files.length > 0 && (
          <Part title="Its files" note={programs ? 'A model reads a file when it needs it. A program runs only in a session with a folder, shut in as any command is, and you are asked each time.' : 'A model reads a file when it needs it.'}>
            <List label="Its files" className="tools__things">
              <Some of={files} first={30}>{(f) => <Row key={f.path} lead={<Icon icon={isProgram(f.path) ? SquareTerminal : isPicture(f.path) ? Picture : FileText} />} title={f.path} end={shortSize(f.size)} badge={isProgram(f.path) && <span className="d-badge">Program</span>} opens={false} onSelect={() => begin({ what: 'skill-file', skill, path: f.path })} />}</Some>
            </List>
          </Part>
        )}
        {skill.allowed_tools?.length ? <Part title="What it asks to use without asking you" note="Shown, and not given: what a model may do is yours to say, not a skill’s."><p className="tools__small d-mono">{skill.allowed_tools.join(', ')}</p></Part> : null}
        <Left of={skill.left_out} title="Left out of it" />
        <Part title="Where it comes from">
          <FactList>
            {skill.author && <Fact name="Its maker">{skill.author}</Fact>}
            {skill.licence && <Fact name="Licence">{skill.licence}</Fact>}
            {skill.compatibility && <Fact name="It needs">{skill.compatibility}</Fact>}
            <Fact name="Added" title={longTime(skill.added_at)}>{moment(skill.added_at)}</Fact>
          </FactList>
        </Part>
      </Inside>
    </Main>
  )
}

/** One file of a skill, as text or as a picture. */
export function SkillFile({ skill, path, onClose }: { skill: Skill; path: string; onClose: () => void }) {
  const file = `/api/v1${at(SKILLS, skill.name)}/file?path=${encodeURIComponent(path)}`
  const [text, setText] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  useEffect(() => {
    if (isPicture(path)) return
    let here = true
    void fetch(file).then(async (r) => {
      if (!r.ok) throw new Error('It could not be read.')
      if (!r.headers.get('content-type')?.startsWith('text/')) throw new Error('This file is not text, so there is nothing to show.')
      const t = await r.text()
      if (here) setText(t)
    }).catch((e: unknown) => { if (here) setProblem(why(e)) })
    return () => { here = false }
  }, [file, path])
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={path} actions={<>{text !== null && <Button onClick={() => void copyText(text)}><Icon icon={Copy} size="sm" />Copy</Button>}<Button variant="primary" onClick={onClose}>Close</Button></>}>
      {isPicture(path) ? <div className="tools__picture"><img src={file} alt={path} /></div> : problem ? <Signal level="note">{problem}</Signal> : text === null ? <Skeleton rows={4} /> : <pre className="d-code tools__text" tabIndex={0} dir="auto">{text || 'It is empty.'}</pre>}
    </Dialog>
  )
}

/* ───────── brought in ───────── */

interface Given { text?: string; archive?: string; files?: { path: string; data: string }[] }
interface Seen { skill: Skill; replaces: boolean; found: { what: string; rule: string; serious: boolean }[] }
interface Checked { skills: Seen[]; left_out: LeftOut[] }

/** Looked at first, whatever way it comes: what each skill is, what it brings along, and what Demido's own reading finds. */
export function AddSkill({ onClose, onDone }: { onClose: () => void; onDone: (name: string) => void }) {
  const [text, setText] = useState('')
  const [seen, setSeen] = useState<{ given: Given; checked: Checked } | null>(null)
  const [only, setOnly] = useState<string[]>([])
  const { busy, send, problem } = useSending()
  const file = useRef<HTMLInputElement>(null), folder = useRef<HTMLInputElement>(null)
  const look = (make: () => Promise<Given>) => send(async () => {
    const given = await make()
    return { given, checked: await coreSend<Checked>('POST', `${SKILLS}/check`, given) }
  }, (s) => { setSeen(s); setOnly(s.checked.skills.map((k) => k.skill.name)) })
  const fromFile = (f: File) => look(async () => (/\.(md|markdown|txt)$/i.test(f.name) ? { text: await f.text() } : { archive: await asBase64(f) }))
  const fromFolder = (all: File[]) => look(async () => {
    const mine = all.filter((f) => !/(^|\/)(\.git|node_modules)\//.test(f.webkitRelativePath))
    if (mine.length > 2000 || mine.reduce((n, f) => n + f.size, 0) > 20_000_000) throw new Error('That folder holds more than Demido takes in at once (20 MB). Choose the skill’s own folder.')
    return { files: await Promise.all(mine.map(async (f) => ({ path: f.webkitRelativePath || f.name, data: await asBase64(f) }))) }
  })
  const add = () => send(() => coreSend<Skill[]>('POST', SKILLS, { ...seen!.given, only }), (done) => {
    toast(done.length === 1 ? `${done[0].name} is added.` : `${plural(done.length, 'skill')} are added.`, undefined, 'task-done')
    onDone(done[0].name)
  })
  const skills = seen?.checked.skills ?? []
  const serious = skills.some((s) => only.includes(s.skill.name) && s.found.some((f) => f.serious))
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={skills.length === 1 ? `Add ${skills[0].skill.name}?` : skills.length ? `Add ${plural(skills.length, 'skill')}?` : 'Add a skill'}
      text={seen ? undefined : 'Instructions for a kind of work: a SKILL.md, by itself or in a folder with files and programs. A model chooses it by what it says it is for.'}
      actions={seen
        ? <><Button onClick={() => setSeen(null)}>Back</Button><Button variant="primary" disabled={busy || !only.length} onClick={() => void add()}>{busy ? 'Keeping it…' : `${serious ? 'Add anyway' : 'Add'}${skills.length > 1 ? ` ${only.length}` : ''}`}</Button></>
        : <><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !text.trim()} onClick={() => void look(async () => ({ text }))}>{busy ? 'Looking at it…' : 'Look at it'}</Button></>}>
      {seen ? (
        <>
          <Some of={skills} first={20}>{(s) => <OneSeen key={s.skill.name} seen={s} alone={skills.length === 1} on={only.includes(s.skill.name)} onChange={(on) => setOnly(on ? [...only, s.skill.name] : only.filter((n) => n !== s.skill.name))} />}</Some>
          <Left of={seen.checked.left_out} title="Not skills Demido can take" />
        </>
      ) : (
        <>
          <div className="tools__run">
            <Button disabled={busy} onClick={() => file.current?.click()}><Icon icon={FileText} size="sm" />A file or an archive…</Button>
            <Button disabled={busy} onClick={() => folder.current?.click()}><Icon icon={FolderOpen} size="sm" />A folder…</Button>
          </div>
          <input ref={file} type="file" hidden aria-label="A skill’s file" accept=".md,.markdown,.txt,.zip,.skill,.tar.gz,.tgz" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) void fromFile(f) }} />
          <input ref={folder} type="file" hidden aria-label="A skill’s folder" {...{ webkitdirectory: '' }} onChange={(e) => { const all = [...(e.target.files ?? [])]; e.target.value = ''; if (all.length) void fromFolder(all) }} />
          <Field label="Or write it here"><textarea className="d-input d-input--mono" rows={9} value={text} dir="auto" placeholder={'---\nname: release-notes\ndescription: Write release notes from a changelog.\n---\n\nRead CHANGELOG.md first…'} onChange={(e) => setText(e.target.value)} /></Field>
        </>
      )}
      {problem}
    </Dialog>
  )
}

function OneSeen({ seen: { skill: s, replaces, found }, alone, on, onChange }: { seen: Seen; alone: boolean; on: boolean; onChange: (on: boolean) => void }) {
  const files = s.files ?? [], programs = files.filter((f) => isProgram(f.path))
  const facts = [files.length ? `${plural(files.length, 'file')}${programs.length ? `, ${plural(programs.length, 'program')} among them` : ''}` : 'only its text', s.licence && `licence: ${s.licence}`, s.compatibility && `needs: ${s.compatibility}`].filter(Boolean).join(' · ')
  return (
    <section className="tools__change">
      {!alone && <Toggle label={s.name} checked={on} onChange={onChange} />}
      <p dir="auto">{s.description}</p>
      <p className="tools__small">{facts.charAt(0).toLocaleUpperCase() + facts.slice(1)}</p>
      {replaces && <Signal level="caution">There is a skill of this name already. This one takes its place.</Signal>}
      {found.length > 0 && <ul className="audit__list">{found.map((f) => <li key={`${f.what}${f.rule}`} data-serious={f.serious ? '' : undefined}><span>{f.what}</span><code>{f.rule}</code></li>)}</ul>}
      <details className="d-disclosure"><summary>Read all of it</summary><div className="d-disclosure__body"><pre className="d-code tools__text" tabIndex={0} dir="auto">{s.text}</pre>{files.length > 0 && <p className="tools__small d-mono">{files.map((f) => f.path).join(', ')}</p>}</div></details>
      <Left of={s.left_out} />
    </section>
  )
}

/** The text of a skill that is here. Its files stay with it, also when it is given another name. */
export function ChangeSkill({ skill, onClose, onDone }: { skill: Skill; onClose: () => void; onDone: (name: string) => void }) {
  const before = skillFile(skill)
  const [text, setText] = useState(before)
  const { busy, send, problem } = useSending()
  const keep = () => send(() => coreSend<Skill[]>('POST', SKILLS, { text, changes: skill.name }), ([done]) => { toast(`${done.name} is changed.`, undefined, 'task-done'); onDone(done.name) })
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`Change ${skill.name}`} text={skill.files?.length ? 'Its files stay as they are.' : undefined}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !text.trim() || text === before} onClick={() => void keep()}>{busy ? 'Keeping it…' : 'Keep'}</Button></>}>
      <Field label="Its text"><textarea className="d-input d-input--mono" rows={16} value={text} dir="auto" onChange={(e) => setText(e.target.value)} /></Field>
      {problem}
    </Dialog>
  )
}
