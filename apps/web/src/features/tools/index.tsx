/* Tools (DECISIONS C6 to C12; research notes 08 and 34): the tools the person installed, each a package
   of a WebAssembly component checked against its publisher's signature, run with only what it asks for.

   Installing shows the publisher's key (to compare with the one they publish) and what the tool asks for, and
   installs only on a yes. An update must be signed with the same key; one that asks for more asks again. The
   guidance a model reads, and the line it sees in the list, are the person's to change, and an update keeps
   the change. Demido's own tools are listed too, as they are: built in.

   MCP servers and skills come in too (C14 to C17): a server is a program, run shut in the sandbox for each call,
   its tools listed once when it is added and asked about as any command a model runs; a skill is guidance only,
   its text given to a model as someone else's, its scripts never run.

   Lists of tools (C19): a signed file someone keeps on the web, added by its address and its keeper's key, browsed
   here and installed from. Every package is looked at before it is installed (C20): by Demido's own reading, and by
   the model the person chose; with one chosen, nothing is installed until it looked. Tools can update by themselves
   (C21), off unless the person turns it on. */
import { useEffect, useState } from 'react'
import { BookOpen, Download, List as ListIcon, Plus, PackagePlus, PenLine, Plug, RefreshCw, Trash2, Wrench } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { coreGet, coreSend } from '@/data/core'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { useModelChoices } from '@/data/model-choices'
import { Button, Dialog, Empty, Glyph, Icon, NotBuilt, Page, Section, Select, Signal, Switch, Brief } from '@/ui'

interface Asks { folder: 'none' | 'read' | 'write'; network: string[] }
interface Manifest { name: string; version: string; publisher: string; publisher_key: string; about: string; does: string; args: { name: string; kind: string; optional: boolean }[]; asks: Asks; updates: string | null }
interface Installed { manifest: Manifest; key_id: string; installed_at: number; guidance: string; edited: boolean; does: string }
interface Checked { manifest: Manifest; key_id: string; replaces: string | null; asks_more: string[]; asks_said: string }
interface Latest { version: string; package: string; signature: string }
interface Found { what: string; rule: string; serious: boolean }
interface Audit { verdict: string; summary: string; findings: string[]; demido: Found[]; model: string | null }
interface Looked { checked: Checked; audit: Audit | null }
interface Listed { name: string; version: string; publisher: string; publisher_key: string; about: string; asks: Asks; package: string; signature: string; home: string | null }
interface ToolList { url: string; key: string; key_id: string; name: string; tools: Listed[]; read_at: number; problem: string | null }
interface ServerTool { name: string; description: string }
interface McpServer { name: string; command: string; tools: ServerTool[]; added_at: number }
interface Skill { name: string; description: string; text: string; added_at: number }

const asksSaid = (a: Asks) => `${a.folder === 'write' ? 'reads and changes files in the folder' : a.folder === 'read' ? 'reads files in the folder' : 'nothing of the folder'}; ${a.network.length ? `pages from ${a.network.join(', ')}` : 'nothing from the internet'}`

const asBase64 = (file: File) => new Promise<string>((done, failed) => {
  const r = new FileReader()
  r.onload = () => done(String(r.result).split(',')[1] ?? '')
  r.onerror = () => failed(new Error('the file could not be read'))
  r.readAsDataURL(file)
})

/** The install button's words: plain when nothing serious was found, "anyway" when something was. */
const installWords = (looked: Looked | null) => looked?.audit && (looked.audit.verdict === 'unsafe' || looked.audit.demido.some((f) => f.serious)) ? 'Install anyway' : 'Trust and install'

/** What Demido's reading and the chosen model found in a package (C20). */
function AuditView({ audit }: { audit: Audit }) {
  const serious = audit.demido.some((f) => f.serious)
  const level = audit.verdict === 'unsafe' || serious ? 'warning' : audit.verdict === 'doubtful' || audit.verdict === 'unclear' ? 'caution' : 'note'
  return (
    <div className="app-stack" style={{ gap: 'var(--d-space-8)' }}>
      {audit.model
        ? <Signal level={level}><strong>{audit.model}: {audit.verdict || 'unclear'}.</strong> {audit.summary}</Signal>
        : <p className="d-type-caption d-text-tertiary">No model looked at it: choose one below the list, under "Before a tool is installed".</p>}
      {audit.findings.length > 0 && <ul className="d-type-caption">{audit.findings.map((f, i) => <li key={i}>{f}</li>)}</ul>}
      <p className="d-type-caption d-text-secondary">{audit.demido.length === 0 ? "Demido's own reading found nothing to say." : "Demido's own reading found:"}</p>
      {audit.demido.length > 0 && <ul className="d-type-caption">{audit.demido.map((f, i) => <li key={i}>{f.serious ? <strong>{f.what}</strong> : f.what} <span className="d-mono d-text-tertiary">({f.rule})</span></li>)}</ul>}
    </div>
  )
}

/** A package checked and looked at: who signed it, what it asks for, what it replaces, the audit. */
function LookedView({ looked }: { looked: Looked }) {
  const checked = looked.checked
  return (
    <>
      <p><strong>{checked.manifest.about}</strong></p>
      <p className="d-text-secondary">By {checked.manifest.publisher}, signed with the key <span className="d-mono">{checked.key_id}</span>. Compare it with the key the publisher shows on their own page: Demido can tell that the package was signed by this key and not changed since, not who holds the key. Updates must be signed with the same key.</p>
      <Signal level={checked.manifest.asks.folder === 'write' || checked.manifest.asks.network.length ? 'caution' : 'note'}>{checked.asks_said}</Signal>
      {checked.replaces && <p className="d-type-caption">It replaces version {checked.replaces}.{checked.asks_more.length ? ` It asks for more than that one: ${checked.asks_more.join(', ')}.` : ''}</p>}
      {looked.audit && <AuditView audit={looked.audit} />}
      <Brief className="d-type-caption d-text-tertiary" text={"It runs shut in, in Wasmtime: no files, no network, no programs, nothing of yours but what it asks for here, and for 30 seconds and 256 MB at most. What it gives back is treated as text from outside."} />
    </>
  )
}

function InstallDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  const [pkg, setPkg] = useState<File | null>(null)
  const [sig, setSig] = useState<File | null>(null)
  const [looked, setLooked] = useState<Looked | null>(null)
  const checked = looked?.checked ?? null
  const [given, setGiven] = useState<{ package: string; signature: string } | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const check = async () => {
    if (!pkg || !sig) return
    setBusy(true); setProblem(null)
    try {
      const g = { package: await asBase64(pkg), signature: await sig.text() }
      setLooked(await coreSend<Looked>('POST', '/tools/look', g))
      setGiven(g)
    } catch (e) {
      setProblem((e as Error).message)
    }
    setBusy(false)
  }
  const install = async () => {
    if (!given) return
    setBusy(true)
    try {
      const done = await coreSend<Installed>('POST', '/tools/install', { ...given, agreed: true })
      toast(`Installed: ${done.manifest.name} ${done.manifest.version}.`, undefined, 'task-done')
      onDone()
    } catch (e) {
      setProblem((e as Error).message)
    }
    setBusy(false)
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={checked ? `Install ${checked.manifest.name} ${checked.manifest.version}?` : 'Install a tool'}
      text={checked ? undefined : 'A tool comes as a package (.demido-tool) and its publisher\'s signature (.minisig). Demido checks the signature first, then shows you who signed it and what the tool asks for.'}
      actions={checked
        ? <><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy} onClick={() => void install()}>{busy ? 'Installing…' : installWords(looked)}</Button></>
        : <><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !pkg || !sig} onClick={() => void check()}>{busy ? 'Looking at it…' : 'Check it'}</Button></>}>
      <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}>
        {!checked && (
          <>
            <label className="d-field"><span className="d-field__label">The package</span><input className="d-input" type="file" accept=".demido-tool,.tar.gz,application/gzip" onChange={(e) => setPkg(e.target.files?.[0] ?? null)} /></label>
            <label className="d-field"><span className="d-field__label">Its signature</span><input className="d-input" type="file" accept=".minisig" onChange={(e) => setSig(e.target.files?.[0] ?? null)} /></label>
          </>
        )}
        {looked && <LookedView looked={looked} />}
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}

function EditDialog({ tool, onClose, onDone }: { tool: Installed; onClose: () => void; onDone: () => void }) {
  const [does, setDoes] = useState(tool.does)
  const [guidance, setGuidance] = useState(tool.guidance)
  const save = async (back = false) => {
    try {
      await coreSend('PUT', `/tools/installed/${encodeURIComponent(tool.manifest.name)}/guidance`, back ? { guidance: null, does: null } : { guidance, does })
      toast(back ? `${tool.manifest.name}: its package's words are back.` : `${tool.manifest.name}: your words are kept, and an update keeps them.`, undefined, 'task-done')
      onDone()
    } catch (e) {
      toast(`Not kept. ${(e as Error).message}`, undefined, 'task-failed')
    }
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`What a model is told about ${tool.manifest.name}`}
      actions={<>{tool.edited && <Button variant="ghost" onClick={() => void save(true)}>Its package's words</Button>}<Button onClick={onClose}>Cancel</Button><Button variant="primary" onClick={() => void save()}>Keep</Button></>}>
      <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}>
        <label className="d-field"><span className="d-field__label">The line in the list of tools</span><input className="d-input" value={does} maxLength={400} onChange={(e) => setDoes(e.target.value)} /><span className="d-field__help">One or two short sentences, saying what a model cannot do without it. Small models read this to choose.</span></label>
        <label className="d-field"><span className="d-field__label">Its guidance</span><textarea className="d-input d-input--mono" rows={10} value={guidance} onChange={(e) => setGuidance(e.target.value)} /><span className="d-field__help">Read when a model picks the tool.</span></label>
      </div>
    </Dialog>
  )
}

function ToolCard({ tool, onChanged }: { tool: Installed; onChanged: () => void }) {
  const [editing, setEditing] = useState(false)
  const [removing, setRemoving] = useState(false)
  const [latest, setLatest] = useState<Latest | null>(null)
  const [looked, setLooked] = useState<Looked | null>(null)
  const [busy, setBusy] = useState(false)
  const m = tool.manifest
  const look = async () => {
    setBusy(true)
    try {
      setLooked(await coreSend<Looked>('POST', `/tools/installed/${encodeURIComponent(m.name)}/look`, {}))
    } catch (e) {
      toast(`Not looked at. ${(e as Error).message}`, undefined, 'task-failed')
    }
    setBusy(false)
  }
  const lookForUpdate = async () => {
    setBusy(true)
    try {
      const l = await coreGet<Latest>(`/tools/installed/${encodeURIComponent(m.name)}/latest`)
      setLatest(l)
      if (l.version === m.version) toast(`${m.name} ${m.version} is the newest.`)
    } catch (e) {
      toast(`Not looked at. ${(e as Error).message}`, undefined, 'task-failed')
    }
    setBusy(false)
  }
  const update = async () => {
    setBusy(true)
    try {
      const done = await coreSend<Installed>('POST', `/tools/installed/${encodeURIComponent(m.name)}/update`, { agreed: true })
      toast(`${m.name} is now ${done.manifest.version}.`, undefined, 'task-done')
      setLooked(null)
      onChanged()
    } catch (e) {
      toast(`Not updated. ${(e as Error).message}`, undefined, 'task-failed')
    }
    setBusy(false)
  }
  return (
    <article className="d-card">
      <header className="d-card__head">
        <Glyph name="task-done" size="1.25rem" style={{ marginTop: '0.125rem' }} label="Installed" />
        <div className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>
          <h3 className="d-card__title"><span className="d-mono">{m.name}</span> {m.version}</h3>
          <span className="d-card__sub">by {m.publisher} · key {tool.key_id} · {asksSaid(m.asks)}{tool.edited ? ' · its guidance is yours' : ''}</span>
        </div>
        <Button size="sm" variant="ghost" onClick={() => setEditing(true)}><Icon icon={PenLine} size="sm" />Guidance</Button>
        {m.updates && <Button size="sm" variant="ghost" disabled={busy} onClick={() => void lookForUpdate()}><Icon icon={RefreshCw} size="sm" />Update?</Button>}
        <Button size="sm" variant="ghost" onClick={() => setRemoving(true)}><Icon icon={Trash2} size="sm" />Remove</Button>
      </header>
      <div className="d-card__body app-stack">
        <p className="d-text-secondary">{m.about}</p>
        <p className="d-type-caption"><span className="d-text-tertiary">A model sees:</span> <span className="d-mono">{m.name}({m.args.map((a) => `${a.name}${a.optional ? '?' : ''}: ${a.kind}`).join(', ')})</span>: {tool.does}</p>
        {latest && latest.version !== m.version && <Signal level="note" actions={<Button size="sm" disabled={busy} onClick={() => void look()}><Icon icon={Download} size="sm" />Look at {latest.version}</Button>}>Version {latest.version} is announced. It is checked against the same publisher's key, and looked at, before anything is replaced.</Signal>}
      </div>
      {looked && <Dialog open wide onOpenChange={(o) => !o && setLooked(null)} title={`Update ${m.name} to ${looked.checked.manifest.version}?`}
        actions={<><Button onClick={() => setLooked(null)}>Cancel</Button><Button variant="primary" disabled={busy} onClick={() => void update()}>{busy ? 'Updating…' : 'Update'}</Button></>}>
        <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}><LookedView looked={looked} /></div>
      </Dialog>}
      {editing && <EditDialog tool={tool} onClose={() => setEditing(false)} onDone={() => { setEditing(false); onChanged() }} />}
      {removing && <Dialog open onOpenChange={(o) => !o && setRemoving(false)} title={`Remove ${m.name}?`} text="Models are no longer offered it, and your edits of its guidance go with it." actions={<><Button onClick={() => setRemoving(false)}>Cancel</Button><Button variant="danger" onClick={() => { setRemoving(false); void coreSend('DELETE', `/tools/installed/${encodeURIComponent(m.name)}`).then(onChanged, (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed')) }}>Remove</Button></>} />}
    </article>
  )
}

function AddServerDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  const [name, setName] = useState('')
  const [command, setCommand] = useState('')
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const add = async () => {
    setBusy(true); setProblem(null)
    try {
      const done = await coreSend<McpServer>('POST', '/tools/mcp', { name, command })
      toast(`Added: ${done.name}, with ${done.tools.length} tool${done.tools.length === 1 ? '' : 's'}.`, undefined, 'task-done')
      onDone()
    } catch (e) {
      setProblem((e as Error).message)
    }
    setBusy(false)
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Add an MCP server"
      text="A server is a program. Demido starts it in the sandbox, with no network and nothing of yours but the session's folder (or a folder of its own), asks it for its tools once, and keeps that list: a server cannot change its tools later without you adding it again."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || name.trim().length < 2 || !command.trim()} onClick={() => void add()}>{busy ? 'Starting it…' : 'Add'}</Button></>}>
      <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}>
        <label className="d-field"><span className="d-field__label">Its name</span><input className="d-input" value={name} maxLength={40} placeholder="notes" onChange={(e) => setName(e.target.value)} /><span className="d-field__help">Small letters, digits and _. Its tools are offered as mcp_name_tool.</span></label>
        <label className="d-field"><span className="d-field__label">The command that starts it</span><input className="d-input d-input--mono" value={command} placeholder="python3 server.py" onChange={(e) => setCommand(e.target.value)} /><span className="d-field__help">Run in Demido's folder mcp/name when the session has none. A server that needs the internet to start (npx, uvx) cannot fetch itself inside the sandbox: install it first.</span></label>
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}

function AddSkillDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  const [text, setText] = useState('')
  const [problem, setProblem] = useState<string | null>(null)
  const add = async () => {
    setProblem(null)
    try {
      const done = await coreSend<Skill>('POST', '/tools/skills', { text })
      toast(`Brought in: ${done.name}.`, undefined, 'task-done')
      onDone()
    } catch (e) {
      setProblem((e as Error).message)
    }
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Bring in a skill"
      text="A skill is a SKILL.md: a name and a description at its top, then instructions. A model is offered it by its description and, when it picks it, is given its text to follow, as text someone else wrote. Its scripts are not run."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={!text.trim()} onClick={() => void add()}>Bring it in</Button></>}>
      <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}>
        <label className="d-field"><span className="d-field__label">Its SKILL.md</span><input className="d-input" type="file" accept=".md,text/markdown,text/plain" onChange={(e) => { const f = e.target.files?.[0]; if (f) void f.text().then(setText) }} /></label>
        <label className="d-field"><span className="d-field__label">Or its text</span><textarea className="d-input d-input--mono" rows={10} value={text} placeholder={'---\nname: release-notes\ndescription: Write release notes from a changelog.\n---\n\nRead CHANGELOG.md first…'} onChange={(e) => setText(e.target.value)} /></label>
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}

function Removable({ what, name, path, onChanged }: { what: string; name: string; path: string; onChanged: () => void }) {
  const [removing, setRemoving] = useState(false)
  return (
    <>
      <Button size="sm" variant="ghost" onClick={() => setRemoving(true)}><Icon icon={Trash2} size="sm" />Remove</Button>
      {removing && <Dialog open onOpenChange={(o) => !o && setRemoving(false)} title={`Remove ${name}?`} text={`Models are no longer offered this ${what}.`} actions={<><Button onClick={() => setRemoving(false)}>Cancel</Button><Button variant="danger" onClick={() => { setRemoving(false); void coreSend('DELETE', path).then(onChanged, (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed')) }}>Remove</Button></>} />}
    </>
  )
}

function External() {
  const [servers, setServers] = useState<McpServer[] | null>(null)
  const [skills, setSkills] = useState<Skill[] | null>(null)
  const [adding, setAdding] = useState<'server' | 'skill' | null>(null)
  const read = () => {
    void coreGet<McpServer[]>('/tools/mcp').then(setServers, () => setServers([]))
    void coreGet<Skill[]>('/tools/skills').then(setSkills, () => setSkills([]))
  }
  useEffect(read, [])
  return (
    <>
      <Section title="MCP servers" about="Programs of other people's that offer tools. Each call starts the server shut in the sandbox; at Balanced every use is asked about, as any command a model runs is. Without a sandbox none is run."
        action={servers?.length ? <Button size="sm" variant="ghost" onClick={() => setAdding('server')}><Icon icon={Plus} />Add</Button> : undefined}>
        <div className="app-stack">
          {servers?.map((s) => (
            <article key={s.name} className="d-card">
              <header className="d-card__head">
                <Glyph name="task-done" size="1.25rem" style={{ marginTop: '0.125rem' }} label="Added" />
                <div className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>
                  <h3 className="d-card__title"><span className="d-mono">{s.name}</span></h3>
                  <span className="d-card__sub d-mono">{s.command}</span>
                </div>
                <Removable what="server's tools" name={s.name} path={`/tools/mcp/${encodeURIComponent(s.name)}`} onChanged={read} />
              </header>
              <div className="d-card__body app-stack">
                {s.tools.map((t) => <p key={t.name} className="d-type-caption"><span className="d-mono">{t.name}</span> <span className="d-text-secondary">{t.description}</span></p>)}
              </div>
            </article>
          ))}
          {servers && servers.length === 0 && <Empty compact icon={Plug} title="No MCP server yet" text="Tools from a program of someone else's, run in the sandbox." action={<Button size="sm" onClick={() => setAdding('server')}>Add an MCP server…</Button>} />}
        </div>
      </Section>
      <Section title="Skills" about="Instructions other people wrote for a kind of task. Only their text is given to a model, fenced as someone else's; nothing of theirs is run."
        action={skills?.length ? <Button size="sm" variant="ghost" onClick={() => setAdding('skill')}><Icon icon={Plus} />Bring in</Button> : undefined}>
        <div className="app-stack">
          {skills?.map((s) => (
            <article key={s.name} className="d-card">
              <header className="d-card__head">
                <Glyph name="task-done" size="1.25rem" style={{ marginTop: '0.125rem' }} label="Brought in" />
                <div className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>
                  <h3 className="d-card__title">{s.name}</h3>
                  <span className="d-card__sub">{s.description || 'No description'}</span>
                </div>
                <Removable what="skill" name={s.name} path={`/tools/skills/${encodeURIComponent(s.name)}`} onChanged={read} />
              </header>
            </article>
          ))}
          {skills && skills.length === 0 && <Empty compact icon={BookOpen} title="No skill yet" text="Instructions for a kind of task. Only their words reach a model." action={<Button size="sm" onClick={() => setAdding('skill')}>Bring in a skill…</Button>} />}
        </div>
      </Section>
      {adding === 'server' && <AddServerDialog onClose={() => setAdding(null)} onDone={() => { setAdding(null); read() }} />}
      {adding === 'skill' && <AddSkillDialog onClose={() => setAdding(null)} onDone={() => { setAdding(null); read() }} />}
    </>
  )
}

function AddListDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  const [url, setUrl] = useState('')
  const [key, setKey] = useState('')
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const add = async () => {
    setBusy(true); setProblem(null)
    try {
      const list = await coreSend<ToolList>('POST', '/tools/lists', { url, key })
      toast(`Added: ${list.name}, ${list.tools.length} tool${list.tools.length === 1 ? '' : 's'}.`, undefined, 'task-done')
      onDone()
    } catch (e) {
      setProblem((e as Error).message)
    }
    setBusy(false)
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title="Add a list of tools"
      text="A list is a file someone keeps on the web, signed with their key. Demido reads it only if it is signed with the key you give here, so take the key from the keeper's own page."
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !url.trim() || !key.trim()} onClick={() => void add()}>{busy ? 'Reading it…' : 'Add'}</Button></>}>
      <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}>
        <label className="d-field"><span className="d-field__label">Where the list is</span><input className="d-input d-input--mono" value={url} placeholder="https://example.org/demido-tools.json" onChange={(e) => setUrl(e.target.value)} /></label>
        <label className="d-field"><span className="d-field__label">Its keeper's key (minisign)</span><input className="d-input d-input--mono" value={key} placeholder="RWQ…" onChange={(e) => setKey(e.target.value)} /></label>
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}

function ListedDialog({ list, tool, onClose, onDone }: { list: ToolList; tool: Listed; onClose: () => void; onDone: () => void }) {
  const [looked, setLooked] = useState<Looked | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(true)
  useEffect(() => {
    coreSend<Looked>('POST', '/tools/listed/look', { list: list.url, name: tool.name }).then(setLooked, (e: Error) => setProblem(e.message)).finally(() => setBusy(false))
  }, [list.url, tool.name])
  const install = async () => {
    setBusy(true)
    try {
      const done = await coreSend<Installed>('POST', '/tools/listed/install', { list: list.url, name: tool.name, agreed: true })
      toast(`Installed: ${done.manifest.name} ${done.manifest.version}.`, undefined, 'task-done')
      onDone()
    } catch (e) {
      setProblem((e as Error).message)
    }
    setBusy(false)
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`Install ${tool.name} ${tool.version}?`}
      text={looked ? undefined : `Downloading it from ${list.name}, checking its signature and looking at it…`}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !looked} onClick={() => void install()}>{busy && looked ? 'Installing…' : installWords(looked)}</Button></>}>
      <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}>
        {looked && <LookedView looked={looked} />}
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}

/** The lists of tools the person added, to browse and install from (C19). */
function Lists({ installed, onChanged }: { installed: Installed[] | null; onChanged: () => void }) {
  const [lists, setLists] = useState<ToolList[] | null>(null)
  const [adding, setAdding] = useState(false)
  const [picked, setPicked] = useState<{ list: ToolList; tool: Listed } | null>(null)
  const [find, setFind] = useState('')
  const read = (now = false) => coreGet<ToolList[]>(`/tools/lists${now ? '?now=true' : ''}`).then(setLists, (e: Error) => toast(`The lists were not read. ${e.message}`, undefined, 'task-failed'))
  useEffect(() => { void read() }, [])
  const has = (name: string) => installed?.find((t) => t.manifest.name === name)
  const words = find.trim().toLowerCase()
  return (
    <Section title="Lists to install from" about="Lists of tools that other people keep, each signed with its keeper's key. Every tool in one is still checked against its publisher's signature, and must be signed with the key the list names."
      action={<><Button size="sm" variant="ghost" onClick={() => void read(true)}><Icon icon={RefreshCw} size="sm" />Read again</Button><Button size="sm" onClick={() => setAdding(true)}><Icon icon={Plus} size="sm" />Add a list…</Button></>}>
      <div className="app-stack">
        {lists && lists.length > 0 && <input className="d-input" type="search" aria-label="Find a tool" placeholder="Find a tool in the lists" value={find} onChange={(e) => setFind(e.target.value)} />}
        {lists?.map((list) => {
          const tools = list.tools.filter((t) => !words || `${t.name} ${t.about} ${t.publisher}`.toLowerCase().includes(words))
          return (
            <article key={list.url} className="d-card">
              <header className="d-card__head">
                <Icon icon={ListIcon} />
                <div className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>
                  <h3 className="d-card__title">{list.name}</h3>
                  <span className="d-card__sub"><span className="d-mono">{list.url}</span> · key {list.key_id} · read {new Date(list.read_at).toLocaleString()}</span>
                </div>
                <Button size="sm" variant="ghost" onClick={() => void coreSend('DELETE', `/tools/lists?url=${encodeURIComponent(list.url)}`).then(() => read(), (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed'))}><Icon icon={Trash2} size="sm" />Remove</Button>
              </header>
              <div className="d-card__body app-stack">
                {list.problem && <Signal level="caution">It could not be read again, so this is the copy from {new Date(list.read_at).toLocaleString()}. {list.problem}</Signal>}
                {tools.map((t) => {
                  const mine = has(t.name)
                  return (
                    <div key={t.name} className="app-row" style={{ alignItems: 'flex-start', gap: 'var(--d-space-12)' }}>
                      <div className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>
                        <span><span className="d-mono">{t.name}</span> {t.version} <span className="d-text-tertiary">by {t.publisher}</span></span>
                        <span className="d-type-caption d-text-secondary">{t.about} · {asksSaid(t.asks)}</span>
                      </div>
                      {mine && mine.manifest.version === t.version
                        ? <span className="d-type-caption d-text-tertiary">Installed</span>
                        : <Button size="sm" onClick={() => setPicked({ list, tool: t })}><Icon icon={Download} size="sm" />{mine ? `Update to ${t.version}` : 'Install…'}</Button>}
                    </div>
                  )
                })}
                {tools.length === 0 && <p className="d-type-caption d-text-tertiary">{list.tools.length ? 'No tool in it matches.' : 'It lists no tools yet.'}</p>}
              </div>
            </article>
          )
        })}
        {lists && lists.length === 0 && <Empty compact icon={ListIcon} title="No list added" text="Demido's own list waits for the project's signing key. Add a list someone gives you, with its keeper's key." />}
      </div>
      {adding && <AddListDialog onClose={() => setAdding(false)} onDone={() => { setAdding(false); void read() }} />}
      {picked && <ListedDialog list={picked.list} tool={picked.tool} onClose={() => setPicked(null)} onDone={() => { setPicked(null); onChanged() }} />}
    </Section>
  )
}

/** Who looks at a tool first, and whether tools update by themselves (C20, C21). */
function BeforeInstall() {
  const auditor = useSetting<string>('tools.audit', '')
  const auto = useSetting<boolean>('tools.auto_update', false)
  const choices = useModelChoices()
  return (
    <Section title="Before a tool is installed" about="A model you choose looks at every tool before it is installed or updated, beside Demido's own reading.">
      <div className="d-card"><div className="d-card__body app-stack">
        <div className="d-field"><span className="d-field__label">The model that looks at tools</span>
          <Select label="The model that looks at tools" value={auditor} onChange={(v) => setSetting('tools.audit', v)}
            options={[{ value: '', label: "None: only Demido's own reading" }, ...choices, ...(auditor && !choices.some((c) => c.value === auditor) ? [{ value: auditor, label: `${auditor} (not here now)` }] : [])]} /></div>
        <Brief className="d-type-caption d-text-secondary" text={"It is given the tool's manifest and guidance, and for an update the version it replaces; nothing of yours. With a model chosen, a tool is installed only once it has looked. A model at a provider costs a little each time; a small model on this computer may miss what a larger one sees, and Demido's own reading is shown whatever it says."} />
        <Switch label="Tools update by themselves" checked={auto} onChange={(v) => setSetting('tools.auto_update', v)} />
        <Brief className="d-type-caption d-text-secondary" text={"Off unless you turn it on. On, every six hours a tool's newer version is installed without asking you when its publisher's key is the same and it asks for nothing more; with a model chosen, only when it found the update fine. Anything else waits for you, and the log says why. You take on not checking each update yourself."} />
      </div></div>
    </Section>
  )
}

export function Tools() {
  const [installed, setInstalled] = useState<Installed[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [adding, setAdding] = useState(false)
  const read = () => coreGet<Installed[]>('/tools/installed').then((t) => { setInstalled(t); setError(null) }, (e: Error) => setError(e.message))
  useEffect(() => { void read() }, [])
  return (
    <Page title="Tools" lead="What a model can ask Demido to do."
      about="Demido's own tools are built in. The ones you install are packages of other people's, each shut in and given only what it asks for."
      actions={<Button variant="primary" onClick={() => setAdding(true)}><Icon icon={PackagePlus} />Install a tool…</Button>}>
      {error && <Signal level="caution">The core did not say. {error}</Signal>}
      <Section title="Installed by you" about="A package is checked against its publisher's signature before anything else: you are shown their key and what the tool asks for, and it is installed only on your yes.">
        <div className="app-stack">
          {installed?.map((t) => <ToolCard key={t.manifest.name} tool={t} onChanged={() => void read()} />)}
          {installed && installed.length === 0 && <Empty compact icon={Wrench} title="No tool installed yet" text="A signed package, checked before anything else." />}
        </div>
      </Section>
      <Lists installed={installed} onChanged={() => void read()} />
      <BeforeInstall />
      <External />
      <NotBuilt block>Demido's own list (it waits for the project's signing key), MCP servers over the network (HTTP) and their prompts and resources, a skill's scripts, a tool's files besides its guidance.</NotBuilt>
      {adding && <InstallDialog onClose={() => setAdding(false)} onDone={() => { setAdding(false); void read() }} />}
    </Page>
  )
}

export const feature: Feature = {
  id: 'tools', title: 'Tools', icon: Wrench, group: 'library', order: 1, path: 'tools', Page: Tools,
  settings: [{ id: 'tools', title: 'Tools', lead: 'Skills and MCP servers are both Tools here.', order: 5, settings: ['tools.use', 'tools.plan'] }],
}
