/* What is done with tools in a dialog of its own: installing and updating one (its publisher's key, what it may do and what
   was found in it, before anything is installed), adding a server, a skill or a list, a tool's words for a model, and taking
   any of them away. One is open at a time; `begin` opens it from wherever it was asked for. */
import { useEffect, useState, type ReactNode } from 'react'
import { Folder, Globe } from 'lucide-react'
import { create } from 'zustand'
import { coreSend } from '@/data/core'
import { refresh } from '@/data/read'
import { toast } from '@/data/toasts'
import type { Audit } from '@/desktop/audit'
import { Button, Dialog, SettingRow, Signal, Skeleton } from '@/ui'
import { plural } from '@/ui/format'
import { Fact, FactList } from '@/ui/list'
import { at, called, folderSaid, INSTALLED, internetSaid, LISTS, SERVERS, skillFile, SKILLS, useLatest, why, type Asks, type Installed, type Listed, type Looked, type McpServer, type Skill, type ToolList } from './kept'

export type Doing =
  | { what: 'install' }
  | { what: 'listed'; list: ToolList; tool: Listed }
  | { what: 'update'; tool: Installed }
  | { what: 'words'; tool: Installed }
  | { what: 'server'; server?: McpServer }
  | { what: 'skill'; skill?: Skill }
  | { what: 'list' }
  /** `path`: what the core is told to delete. */
  | { what: 'remove'; name: string; text: string; path: string }

const useDoing = create<{ doing: Doing | null }>(() => ({ doing: null }))
export const begin = (doing: Doing) => useDoing.setState({ doing })

/** The dialog that is open, if one is. `onMade`: something new is there, to be shown. */
export function Doings({ onMade }: { onMade: (place: string, name: string) => void }) {
  const doing = useDoing((s) => s.doing)
  const close = () => useDoing.setState({ doing: null })
  // Left with one open, the screen opens without it the next time.
  useEffect(() => close, [])
  if (!doing) return null
  const made = (place: string, name: string) => { close(); refresh('/tools/'); onMade(place, name) }
  switch (doing.what) {
    case 'install': return <FromFiles onClose={close} onDone={(n) => made('installed', n)} />
    case 'listed': return <FromList list={doing.list} tool={doing.tool} onClose={close} onDone={(n) => made('installed', n)} />
    case 'update': return <Update tool={doing.tool} onClose={close} onDone={(n) => made('installed', n)} />
    case 'words': return <Words tool={doing.tool} onClose={close} onDone={(n) => made('installed', n)} />
    case 'server': return <AddServer server={doing.server} onClose={close} onDone={(n) => made('servers', n)} />
    case 'skill': return <AddSkill skill={doing.skill} onClose={close} onDone={(n) => made('skills', n)} />
    case 'list': return <AddList onClose={close} onDone={(n) => made('lists', n)} />
    case 'remove': return <Remove {...doing} onClose={close} />
  }
}

/** Something sent to the core from a dialog: whether it is under way, and why it was refused, said in the dialog. */
function useSending() {
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const send = async <T,>(ask: () => Promise<T>, then: (answer: T) => void) => {
    setBusy(true); setProblem(null)
    try { const answer = await ask(); setBusy(false); then(answer) } catch (e) { setBusy(false); setProblem(why(e)) }
  }
  return { busy, send, problem: problem && <Signal level="caution">{problem}</Signal> }
}
const Form = ({ children }: { children: ReactNode }) => <div className="app-stack tools__form">{children}</div>
const Field = ({ label, help, children }: { label: string; help?: ReactNode; children: ReactNode }) => <label className="d-field"><span className="d-field__label">{label}</span>{children}{help && <span className="d-field__help">{help}</span>}</label>

/* ───────── a package, before it is installed ───────── */

const asBase64 = (file: File) => new Promise<string>((done, failed) => {
  const r = new FileReader()
  r.onload = () => done(String(r.result).split(',')[1] ?? '')
  r.onerror = () => failed(new Error('The file could not be read.'))
  r.readAsDataURL(file)
})

const VERDICT: Record<string, { words: string; tone?: 'caution' | 'danger' }> = { fine: { words: 'Fine' }, doubtful: { words: 'Doubtful', tone: 'caution' }, unsafe: { words: 'Unsafe', tone: 'danger' } }
const isSerious = (audit: Audit | null) => Boolean(audit && (audit.verdict === 'unsafe' || audit.demido.some((f) => f.serious)))
/** The install button's words: plain when nothing serious was found, "anyway" when something was. */
const installWords = (looked: Looked | null) => (isSerious(looked?.audit ?? null) ? 'Install anyway' : 'Trust and install')

/** What Demido's own reading and the chosen model found in a package (DECISIONS C20). */
function Found({ audit }: { audit: Audit }) {
  const said = VERDICT[audit.verdict] ?? { words: 'Could not tell', tone: 'caution' as const }
  return (
    <div className="audit">
      <p className="audit__head">What Demido’s own reading of it found</p>
      {audit.demido.length === 0 ? <p className="audit__none">Nothing to tell you about.</p> : (
        <ul className="audit__list">{audit.demido.map((f) => <li key={`${f.what}${f.rule}`} data-serious={f.serious ? '' : undefined}><span>{f.what}</span><code>{f.rule}</code></li>)}</ul>
      )}
      {audit.model ? (
        <>
          <p className="audit__head">{audit.model} looked at it, having read only the tool<span className="d-badge" data-tone={said.tone}>{said.words}</span></p>
          {audit.summary && <p className="audit__said">“{audit.summary}”</p>}
          {audit.findings.length > 0 && <ul className="audit__list audit__list--said">{audit.findings.map((f) => <li key={f}><span>{f}</span></li>)}</ul>}
        </>
      ) : <p className="audit__none">No model looked at it. One can look at every tool first: choose it in Checks and updates, at the top of the installed tools.</p>}
    </div>
  )
}

/** What a package may reach, all of it in view: a site it reads from is never cut off. */
export const May = ({ asks, children }: { asks: Asks; children?: ReactNode }) => (
  <div className="d-settings">
    <SettingRow icon={Folder} label="Your files" desc={folderSaid(asks)} />
    <SettingRow icon={Globe} label="The internet" desc={internetSaid(asks)} />
    {children}
  </div>
)

/** A package checked and looked at: what it does and may do, who signed it, what it replaces, what was found in it. */
function Package({ looked: { checked, audit } }: { looked: Looked }) {
  const m = checked.manifest
  return (
    <>
      <p>{m.about}</p>
      {isSerious(audit) && <Signal level="warning">Something serious was found in it. Read what, below, before you install it.</Signal>}
      {checked.asks_more.length > 0 && <Signal level="caution">It asks for more than version {checked.replaces}: {checked.asks_more.join(', ')}.</Signal>}
      <May asks={m.asks} />
      <FactList>
        <Fact name="Publisher">{m.publisher}</Fact>
        <Fact name="Their key"><span className="d-mono">{checked.key_id}</span></Fact>
        {checked.replaces && <Fact name="Replaces">Version {checked.replaces}</Fact>}
      </FactList>
      <p className="tools__small">Compare the key with the one on the publisher’s own page. Demido can tell that this key signed the tool and that nothing was changed since, but not who holds the key. An update must be signed with the same one.</p>
      {audit && <Found audit={audit} />}
      <p className="tools__small">It runs shut in: no programs, nothing of yours but what is listed here, and at most 30 seconds and 256 MB at a time. What it gives back is treated as someone else’s words.</p>
    </>
  )
}

function FromFiles({ onClose, onDone }: { onClose: () => void; onDone: (name: string) => void }) {
  const [pkg, setPkg] = useState<File | null>(null)
  const [sig, setSig] = useState<File | null>(null)
  const [given, setGiven] = useState<{ files: { package: string; signature: string }; looked: Looked } | null>(null)
  const { busy, send, problem } = useSending()
  const m = given?.looked.checked.manifest
  const check = () => send(async () => {
    const files = { package: await asBase64(pkg!), signature: await sig!.text() }
    return { files, looked: await coreSend<Looked>('POST', '/tools/look', files) }
  }, setGiven)
  const install = () => send(() => coreSend<Installed>('POST', '/tools/install', { ...given!.files, agreed: true }), (done) => {
    toast(`${called(done.manifest.name)} ${done.manifest.version} is installed.`, undefined, 'task-done')
    onDone(done.manifest.name)
  })
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={m ? `Install ${called(m.name)} ${m.version}?` : 'Install a tool from its files'}
      text={m ? undefined : 'A tool comes as two files: the tool, and its publisher’s signature. Demido checks the signature first, then shows you who signed it and what the tool may do.'}
      actions={m
        ? <><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy} onClick={() => void install()}>{busy ? 'Installing…' : installWords(given!.looked)}</Button></>
        : <><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !pkg || !sig} onClick={() => void check()}>{busy ? 'Looking at it…' : 'Check it'}</Button></>}>
      <Form>
        {given ? <Package looked={given.looked} /> : (
          <>
            <Field label="The tool" help="Its name ends in .demido-tool"><input className="d-input" type="file" accept=".demido-tool,.tar.gz,application/gzip" onChange={(e) => setPkg(e.target.files?.[0] ?? null)} /></Field>
            <Field label="Its signature" help="Its name ends in .minisig"><input className="d-input" type="file" accept=".minisig" onChange={(e) => setSig(e.target.files?.[0] ?? null)} /></Field>
          </>
        )}
        {problem}
      </Form>
    </Dialog>
  )
}

/** One that is fetched first: looked at as soon as the dialog opens, and put in place on the person's yes. */
function Fetched({ title, waiting, look, install, words, onClose }: { title: string; waiting: string; look: () => Promise<Looked>; install: () => Promise<void>; words: (looked: Looked | null) => string; onClose: () => void }) {
  const [looked, setLooked] = useState<Looked | null>(null)
  const [round, setRound] = useState(0)
  const { busy, send, problem } = useSending()
  useEffect(() => {
    let here = true
    void send(look, (l) => { if (here) setLooked(l) })
    return () => { here = false }
  }, [round])
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={title} text={looked ? undefined : waiting}
      actions={<><Button onClick={onClose}>Cancel</Button>{!looked && problem ? <Button variant="primary" onClick={() => setRound((n) => n + 1)}>Try again</Button> : <Button variant="primary" disabled={busy || !looked} onClick={() => void send(install, () => {})}>{busy && looked ? 'Installing…' : words(looked)}</Button>}</>}>
      <Form>
        {looked ? <Package looked={looked} /> : !problem && <Skeleton rows={3} />}
        {problem}
      </Form>
    </Dialog>
  )
}
function FromList({ list, tool, onClose, onDone }: { list: ToolList; tool: Listed; onClose: () => void; onDone: (name: string) => void }) {
  return (
    <Fetched title={`Install ${called(tool.name)} ${tool.version}?`} waiting={`Fetching it, checking its signature and looking at it. It is on the list “${list.name}”.`} words={installWords} onClose={onClose}
      look={() => coreSend<Looked>('POST', '/tools/listed/look', { list: list.url, name: tool.name })}
      install={async () => {
        const done = await coreSend<Installed>('POST', '/tools/listed/install', { list: list.url, name: tool.name, agreed: true })
        toast(`${called(done.manifest.name)} ${done.manifest.version} is installed.`, undefined, 'task-done')
        onDone(done.manifest.name)
      }} />
  )
}
function Update({ tool: { manifest: m }, onClose, onDone }: { tool: Installed; onClose: () => void; onDone: (name: string) => void }) {
  return (
    <Fetched title={`Update ${called(m.name)}?`} waiting="Fetching the new version, checking its signature and looking at it." words={(l) => (isSerious(l?.audit ?? null) ? 'Update anyway' : 'Update')} onClose={onClose}
      look={() => coreSend<Looked>('POST', `${at(INSTALLED, m.name)}/look`, {})}
      install={async () => {
        const done = await coreSend<Installed>('POST', `${at(INSTALLED, m.name)}/update`, { agreed: true })
        useLatest.setState({ [m.name]: undefined })
        toast(`${called(m.name)} is now ${done.manifest.version}.`, undefined, 'task-done')
        onDone(m.name)
      }} />
  )
}

/* ───────── what a model is told ───────── */

function Words({ tool, onClose, onDone }: { tool: Installed; onClose: () => void; onDone: (name: string) => void }) {
  const [does, setDoes] = useState(tool.does)
  const [guidance, setGuidance] = useState(tool.guidance)
  const { busy, send, problem } = useSending()
  const name = tool.manifest.name
  const save = (back = false) => send(() => coreSend('PUT', `${at(INSTALLED, name)}/guidance`, back ? { guidance: null, does: null } : { guidance, does }), () => {
    toast(back ? `${called(name)} has its publisher’s words again.` : 'Your words are kept, also when the tool is updated.', undefined, 'task-done')
    onDone(name)
  })
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`What a model is told about ${called(name)}`}
      actions={<>{tool.edited && <Button variant="ghost" disabled={busy} onClick={() => void save(true)}>Back to its publisher’s words</Button>}<Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || (does === tool.does && guidance === tool.guidance)} onClick={() => void save()}>Keep</Button></>}>
      <Form>
        <Field label="When to use it" help="One or two short sentences: what a model cannot do without it. A model chooses by this line."><input className="d-input" value={does} maxLength={400} dir="auto" onChange={(e) => setDoes(e.target.value)} /></Field>
        <Field label="How to use it" help="Read once a model has chosen the tool."><textarea className="d-input d-input--mono" rows={10} value={guidance} dir="auto" onChange={(e) => setGuidance(e.target.value)} /></Field>
        {problem}
      </Form>
    </Dialog>
  )
}

/* ───────── servers, skills, lists ───────── */

/** A server added, or one that is there started another way: the core asks it for its tools again and keeps the new list. */
function AddServer({ server, onClose, onDone }: { server?: McpServer; onClose: () => void; onDone: (name: string) => void }) {
  const [name, setName] = useState(server?.name ?? '')
  const [command, setCommand] = useState(server?.command ?? '')
  const { busy, send, problem } = useSending()
  const add = () => send(() => coreSend<McpServer>('POST', SERVERS, { name, command }), (done) => {
    toast(`${called(done.name)} is ${server ? 'changed' : 'added'}, with ${plural(done.tools.length, 'tool')}.`, undefined, 'task-done')
    onDone(done.name)
  })
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={server ? `How ${called(server.name)} is started` : 'Add a server'}
      text="A server is a program that offers tools (an MCP server). Demido starts it shut in, without the internet and with nothing of yours but the session’s folder, and asks it once which tools it has. It cannot change them later unless you read them again."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || name.trim().length < 2 || !command.trim() || (server && command.trim() === server.command)} onClick={() => void add()}>{busy ? 'Starting it…' : server ? 'Change' : 'Add'}</Button></>}>
      <Form>
        {!server && <Field label="Its name" help="Small letters, digits and _"><input className="d-input" value={name} maxLength={40} placeholder="notes" autoCapitalize="off" spellCheck={false} onChange={(e) => setName(e.target.value)} /></Field>}
        <Field label="The command that starts it" help="A server that would fetch itself first (npx, uvx) cannot: install it on this computer, then start it from there."><input className="d-input d-input--mono" value={command} placeholder="python3 server.py" autoCapitalize="off" spellCheck={false} onChange={(e) => setCommand(e.target.value)} /></Field>
        {problem}
      </Form>
    </Dialog>
  )
}

function AddSkill({ skill, onClose, onDone }: { skill?: Skill; onClose: () => void; onDone: (name: string) => void }) {
  const before = skill ? skillFile(skill) : ''
  const [text, setText] = useState(before)
  const { busy, send, problem } = useSending()
  const add = () => send(async () => {
    const done = await coreSend<Skill>('POST', SKILLS, { text })
    // Under another name it is another skill to the core: the one it was changed from goes.
    if (skill && done.name !== skill.name) await coreSend('DELETE', at(SKILLS, skill.name))
    return done
  }, (done) => {
    toast(`${done.name} is ${skill ? 'changed' : 'added'}.`, undefined, 'task-done')
    onDone(done.name)
  })
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={skill ? `Change ${skill.name}` : 'Add a skill'}
      text={skill ? undefined : 'A skill is a text file (SKILL.md): a name and a description at its top, then instructions. A model chooses it by its description and is then given its text, as someone else’s words. Nothing in it is run.'}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !text.trim() || text === before} onClick={() => void add()}>{busy ? 'Keeping it…' : skill ? 'Keep' : 'Add'}</Button></>}>
      <Form>
        {!skill && <Field label="Its file"><input className="d-input" type="file" accept=".md,text/markdown,text/plain" onChange={(e) => { const f = e.target.files?.[0]; if (f) void f.text().then(setText) }} /></Field>}
        <Field label={skill ? 'Its text' : 'Or its text'}><textarea className="d-input d-input--mono" rows={skill ? 16 : 10} value={text} dir="auto" placeholder={'---\nname: release-notes\ndescription: Write release notes from a changelog.\n---\n\nRead CHANGELOG.md first…'} onChange={(e) => setText(e.target.value)} /></Field>
        {problem}
      </Form>
    </Dialog>
  )
}

function AddList({ onClose, onDone }: { onClose: () => void; onDone: (name: string) => void }) {
  const [url, setUrl] = useState('')
  const [key, setKey] = useState('')
  const { busy, send, problem } = useSending()
  const add = () => send(() => coreSend<ToolList>('POST', LISTS, { url: url.trim(), key: key.trim() }), (list) => {
    toast(`${list.name} is added, with ${plural(list.tools.length, 'tool')}.`, undefined, 'task-done')
    onDone(list.url)
  })
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Add a list of tools"
      text="A list is a file someone keeps on the internet, signed with their key. Demido reads it only while that key signed it, so take the key from the page of whoever keeps the list."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !url.trim() || !key.trim()} onClick={() => void add()}>{busy ? 'Reading it…' : 'Add'}</Button></>}>
      <Form>
        <Field label="Its address"><input className="d-input d-input--mono" type="url" value={url} placeholder="https://example.org/demido-tools.json" onChange={(e) => setUrl(e.target.value)} /></Field>
        <Field label="The key it is signed with"><input className="d-input d-input--mono" value={key} placeholder="RWQ…" spellCheck={false} onChange={(e) => setKey(e.target.value)} /></Field>
        {problem}
      </Form>
    </Dialog>
  )
}

function Remove({ name, text, path, onClose }: { name: string; text: string; path: string; onClose: () => void }) {
  const { busy, send, problem } = useSending()
  const go = () => send(() => coreSend('DELETE', path), () => { toast(`${name} is removed.`, undefined, 'task-done'); refresh('/tools/'); onClose() })
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Remove ${name}?`} text={text} actions={<><Button onClick={onClose}>Cancel</Button><Button variant="danger" disabled={busy} onClick={() => void go()}>Remove</Button></>}>
      {problem && <Form>{problem}</Form>}
    </Dialog>
  )
}
