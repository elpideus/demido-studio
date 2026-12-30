/* What is done with a server in a dialog: adding one or changing how it is reached, signing in to it and out again, looking
   at what it changed before saying yes to it, and removing it (DECISIONS C22 to C26). */
import { useEffect, useRef, useState } from 'react'
import { ExternalLink, LogIn, Plus, X } from 'lucide-react'
import { coreGet, coreSend, onCoreEvent } from '@/data/core'
import { openOutside } from '@/data/outside'
import { refresh } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Glyph, Icon, Segmented, Select, Signal, Toggle } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { Some } from '@/ui/list'
import { Field, useSending } from './dialogs'
import type { FoundAddress, FoundServer } from './find'
import { Fields } from './form'
import { at, hostOf, SERVERS, serverCalled, titled, type McpServer, type ServerTool } from './kept'
import { folderOf, pasted, type Pasted } from './pasted'
import { filledIn, firstIn, givenBy, plainFields } from './schema'
import { has } from './server'

/* ───────── added, or reached another way ───────── */

/** A name for a server from where it is: `mcp.linear.app` is "linear". */
export function nameFrom(address: string): string {
  let host = ''
  try { host = new URL(address).hostname } catch { return '' }
  if (/^[\d.]+$/.test(host) || host === 'localhost') return ''
  const parts = host.split('.').filter((p) => !['www', 'mcp', 'api', 'server'].includes(p))
  const name = (parts.length > 1 ? parts.at(-2)! : parts[0] ?? '').toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^[_\d]+|_+$/g, '').slice(0, 40)
  return name.length > 1 ? name : ''
}
/** An address on this computer or in the home network, which the person has to say is theirs. */
const looksNear = (address: string) => { try { const h = new URL(address).hostname; return h === 'localhost' || h.endsWith('.localhost') || h.endsWith('.local') || h.endsWith('.lan') || !h.includes('.') || /^(127|10|192\.168|172\.(1[6-9]|2\d|3[01]))\./.test(h) || h.startsWith('[') } catch { return false } }

interface Head { name: string; value: string }
/** `found`: one from the registry, with the address of it that was chosen. */
export function AddServer({ server, found, onClose, onDone }: { server?: McpServer; found?: { server: FoundServer; address: FoundAddress }; onClose: () => void; onDone: (name: string) => void }) {
  const blanks = found ? plainFields(found.address.blanks) : []
  const wants = found ? plainFields(found.address.headers) : []
  const [kind, setKind] = useState<'address' | 'command'>(server?.command ? 'command' : 'address')
  const [address, setAddress] = useState(server?.address ?? found?.address.url ?? '')
  const [command, setCommand] = useState(server?.command ?? '')
  // Its folder, as the command tells it until the person says otherwise.
  const [said, setSaid] = useState<string | null>(server ? server.folder ?? '' : null)
  const folder = said ?? folderOf(command)
  const [name, setName] = useState(server?.name ?? '')
  const [near, setNear] = useState(server?.near ?? false)
  const [heads, setHeads] = useState<Head[]>([])
  const [filled, setFilled] = useState(() => ({ blanks: firstIn(blanks), wants: firstIn(wants) }))
  const [wrong, setWrong] = useState<Record<string, string>>({})
  const { busy, send, problem } = useSending()
  const typed = address.trim()
  const usual = found ? found.server.title.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^[_\d]+|_+$/g, '').slice(0, 40) || nameFrom(typed.replace(/\{[^}]*\}/g, 'x')) : nameFrom(typed)
  const mine = name.trim() || (kind === 'address' ? usual : '')
  // A name says nothing of where it leads: the core finds that out, and then the person is asked too.
  const [leadsNear, setLeadsNear] = useState('')
  const isNear = near || looksNear(typed) || (typed !== '' && leadsNear === typed)
  const same = server && !heads.length && (kind === 'command' ? command.trim() === server.command && folder.trim() === (server.folder ?? '') : near === Boolean(server.near))
  // Its settings for another program, pasted where the address goes: the form is filled with them.
  const [others, setOthers] = useState<Pasted[]>([])
  const [which, setWhich] = useState('0')
  const [env, setEnv] = useState<string[]>([])
  const fill = (p: Pasted) => { setKind(p.address ? 'address' : 'command'); setAddress(p.address ?? ''); setCommand(p.command ?? ''); setSaid(p.folder ?? null); setName(p.name); setHeads(p.headers); setEnv(p.env) }
  const typedIn = (text: string, set: (text: string) => void) => {
    const all = server ? null : pasted(text)
    setOthers(all ?? []); setWhich('0'); setEnv([])
    if (all) fill(all[0]); else set(text)
  }
  const add = () => {
    const a = givenBy(blanks, filled.blanks), h = givenBy(wants, filled.wants)
    setWrong({ ...a.wrong, ...h.wrong })
    if (Object.keys({ ...a.wrong, ...h.wrong }).length) return
    const headers = [...Object.entries(h.args).map(([n, v]) => ({ name: n, value: String(v) })), ...heads.filter((x) => x.name.trim() || x.value.trim())]
    // Only where a server of that name is meant: one added elsewhere meanwhile is not written over.
    const body = { changes: Boolean(server), ...(kind === 'command' ? { name: mine, command: command.trim(), folder: folder.trim() || undefined } : { name: mine, address: found ? filledIn(typed, a.args as Record<string, string>) : typed, near: near && isNear, headers, from: found?.server.name ?? server?.from }) }
    const asked = () => coreSend<McpServer>('POST', SERVERS, body).catch((e: Error) => { if (e.message.includes('my own network')) setLeadsNear(typed); throw e })
    void send(asked, (done) => {
      if (done.wants) toast(`${serverCalled(done)} is ${server ? 'changed' : 'added'}. It asks you to sign in.`, undefined, 'needs-input')
      else toast(`${serverCalled(done)} is ${server ? 'changed' : 'added'}, with ${has(done)}.`, undefined, 'task-done')
      onDone(done.name)
    })
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={server ? `How ${serverCalled(server)} is ${server.address ? 'reached' : 'started'}` : found ? `Add ${found.server.title}` : 'Add a server'}
      text={server ? undefined : found ? `It is at ${hostOf(typed.replace(/\{[^}]*\}/g, 'x'))}. What a model gives its tools goes there.` : 'A server offers tools that others made (an MCP server). Demido asks it what it has, and shows you.'}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || mine.length < 2 || (kind === 'command' ? !command.trim() : !typed) || same} onClick={add}>{busy ? (kind === 'command' ? 'Starting it…' : 'Asking it…') : server ? 'Change' : 'Add'}</Button></>}>
      {!server && !found && <Segmented fill label="What kind of server" value={kind} onChange={setKind} options={[{ value: 'address', label: 'At an address' }, { value: 'command', label: 'A program here' }]} />}
      {kind === 'address' ? (
        <>
          {!found && <Field label="Its address" help={server ? 'To reach another address, add it as a server of its own.' : 'As its maker writes it: it often ends in /mcp. Its settings for another program can be pasted here too.'}><input className="d-input d-input--mono" type="url" value={address} readOnly={Boolean(server)} placeholder="https://mcp.example.com/mcp" autoCapitalize="off" spellCheck={false} onChange={(e) => typedIn(e.target.value, setAddress)} /></Field>}
          {blanks.length > 0 && <Fields of={blanks} filled={filled.blanks} wrong={wrong} onChange={(b) => { setFilled({ ...filled, blanks: b }); setWrong({}) }} />}
          {isNear && <Toggle label="It is on this computer or my own network" checked={near} onChange={setNear} />}
          {wants.length > 0 && <Fields of={wants} filled={filled.wants} wrong={wrong} onChange={(w) => { setFilled({ ...filled, wants: w }); setWrong({}) }} />}
          {heads.map((h, i) => (
            <div key={i} className="tools__head">
              <Field label="Header"><input className="d-input d-input--mono" value={h.name} placeholder="Authorization" autoCapitalize="off" spellCheck={false} onChange={(e) => setHeads(heads.map((x, n) => (n === i ? { ...x, name: e.target.value } : x)))} /></Field>
              <Field label="What is in it"><input className="d-input d-input--mono" type="password" value={h.value} placeholder="Bearer …" autoComplete="off" onChange={(e) => setHeads(heads.map((x, n) => (n === i ? { ...x, value: e.target.value } : x)))} /></Field>
              <Button variant="ghost" iconOnly aria-label="Leave this header out" onClick={() => setHeads(heads.filter((_, n) => n !== i))}><Icon icon={X} /></Button>
            </div>
          ))}
          <div className="tools__run">
            <Button size="sm" variant="ghost" onClick={() => setHeads([...heads, { name: heads.length || server?.headers?.length ? '' : 'Authorization', value: '' }])}><Icon icon={Plus} size="sm" />{server?.headers?.length ? 'Give other keys…' : 'It wants a key…'}</Button>
            {server?.headers?.length ? <span className="tools__small">It has {server.headers.join(', ')}. New ones take their place.</span> : <span className="tools__small">Only if its maker gave you one. A sign-in comes by itself.</span>}
          </div>
        </>
      ) : (
        <>
        <Field label="The command that starts it" help="It runs shut in, without the internet. One that would fetch itself first (npx, uvx) cannot: install it on this computer, then start it from there."><input className="d-input d-input--mono" value={command} placeholder="python3 server.py" autoCapitalize="off" spellCheck={false} onChange={(e) => typedIn(e.target.value, setCommand)} /></Field>
        <Field label="The folder it is in" help="Only for a program in a folder of yours: it starts there, and may read what is in it, not change it."><input className="d-input d-input--mono" value={folder} placeholder="Leave it empty for one that is installed" autoCapitalize="off" spellCheck={false} onChange={(e) => setSaid(e.target.value)} /></Field>
        </>
      )}
      {others.length > 1 && <div className="d-field"><span className="d-field__label">Which one</span><Select label="Which one" value={which} onChange={(w) => { setWhich(w); fill(others[Number(w)]) }} options={others.map((o, i) => ({ value: String(i), label: o.name || o.address || o.command! }))} /><span className="d-field__help">There are {others.length} in what you pasted. Each is added by itself.</span></div>}
      {env.length > 0 && <p className="tools__small">It is meant to be started with {env.join(', ')} set. Demido starts it with nothing of yours: a server that needs a key of a service is better reached at that service’s address.</p>}
      {!server && <Field label="Your name for it" help="Small letters, digits and _"><input className="d-input" value={name} maxLength={40} placeholder={usual || 'notes'} autoCapitalize="off" spellCheck={false} onChange={(e) => setName(e.target.value)} /></Field>}
      {found && <p className="tools__small">Its maker put it in the registry as {found.server.name}. The registry does not say whether a server is good.</p>}
      {problem}
    </Dialog>
  )
}

/* ───────── signed in, and out ───────── */

interface Begun { address: string; service: string; comes_back_to: string }
export function SignIn({ server, onClose, onDone }: { server: McpServer; onClose: () => void; onDone: (name: string) => void }) {
  const [begun, setBegun] = useState<Begun | null>(null)
  const [opened, setOpened] = useState(false)
  const [ended, setEnded] = useState('')
  const [own, setOwn] = useState<{ id: string; secret: string } | null>(null)
  const { busy, send, problem } = useSending()
  const name = serverCalled(server), path = `${at(SERVERS, server.name)}/sign-in`
  const finished = useRef(false)
  const done = (now: McpServer) => {
    if (finished.current) return
    finished.current = true
    toast(now.wants ? `Signed in to ${name}, but it wants more.` : `Signed in to ${name}. It has ${has(now)}.`, undefined, 'task-done')
    onDone(server.name)
  }
  // The browser comes back to Demido, not to this window: the core tells when it did.
  useEffect(() => onCoreEvent('mcp.signed_in', (e) => {
    if (e.subject !== server.name) return
    void coreGet<McpServer[]>(SERVERS).then((all) => done(all.find((s) => s.name === server.name) ?? server), () => done(server))
  }), [server.name])
  const begin = () => send(() => coreSend<Begun>('POST', path, own?.id.trim() ? { client: { id: own.id.trim(), secret: own.secret.trim() || undefined } } : {}), setBegun)
  // Closed before it was done, what was begun is let go: an answer that comes later is taken by nobody.
  const leave = () => { if (begun && !finished.current) void coreSend('DELETE', path).catch(() => {}); onClose() }
  return (
    <Dialog open wide onOpenChange={(o) => !o && leave()} title={`Sign in to ${name}`}
      text={begun ? undefined : 'You sign in on a page of theirs, in your own browser. Demido never sees your password, and keeps what lets it in locked in its vault.'}
      actions={<><Button onClick={leave}>Cancel</Button>{begun
        ? <Button variant={opened ? undefined : 'primary'} onClick={() => { openOutside(begun.address); setOpened(true) }}><Icon icon={ExternalLink} size="sm" />{opened ? 'Open it again' : `Open ${begun.service}`}</Button>
        : <Button variant="primary" disabled={busy || (own !== null && !own.id.trim())} onClick={() => void begin()}><Icon icon={LogIn} size="sm" />{busy ? 'Asking it…' : 'Go on'}</Button>}</>}>
      {begun ? (
        <>
          <Signal level="note">The page is at <strong>{begun.service}</strong>. Sign in only if you know that name, and look for it in your browser’s address.</Signal>
          {opened && <p className="tools__far" role="status"><Glyph name="task-running" busy />Waiting for you to finish there…</p>}
          {opened && (
            <details className="d-disclosure"><summary>It ended at a page that does not open</summary><div className="d-disclosure__body tools__fields">
              <Field label="The address it ended at" help={`Copy it from your browser, all of it. It begins with ${begun.comes_back_to}`}><input className="d-input d-input--mono" value={ended} spellCheck={false} autoComplete="off" onChange={(e) => setEnded(e.target.value)} /></Field>
              <div><Button size="sm" disabled={busy || !ended.trim()} onClick={() => void send(() => coreSend<McpServer>('POST', '/tools/sign-in/answer', { address: ended.trim() }), done)}>{busy ? 'Finishing…' : 'Finish'}</Button></div>
            </div></details>
          )}
        </>
      ) : own ? (
        <div className="tools__fields">
          <Field label="Client id" help="From the app you made for Demido on their page."><input className="d-input d-input--mono" value={own.id} autoComplete="off" spellCheck={false} onChange={(e) => setOwn({ ...own, id: e.target.value })} /></Field>
          <Field label="Client secret" help="Only if they gave you one."><input className="d-input d-input--mono" type="password" value={own.secret} autoComplete="off" onChange={(e) => setOwn({ ...own, secret: e.target.value })} /></Field>
        </div>
      ) : <div><Button size="sm" variant="ghost" onClick={() => setOwn({ id: '', secret: '' })}>I have a client id for it…</Button></div>}
      {problem}
    </Dialog>
  )
}

const notTakenBack = (service: string | undefined) => (service ? ` ${hostOf(service)} did not take it back: end it on your account’s page there.` : ' They did not take it back: end it on your account’s page there.')

export function SignOut({ server, onClose }: { server: McpServer; onClose: () => void }) {
  const { busy, send, problem } = useSending()
  const name = serverCalled(server)
  const go = () => send(() => coreSend<{ taken_back?: boolean }>('DELETE', `${at(SERVERS, server.name)}/sign-in`), ({ taken_back }) => {
    toast(`Signed out of ${name}.${taken_back === false ? notTakenBack(server.sign_in?.issuer) : ''}`, undefined, 'task-done')
    refresh(SERVERS); onClose()
  })
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Sign out of ${name}?`} text="Models cannot use it until you sign in again. The server stays in Demido." actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy} onClick={() => void go()}>{busy ? 'Signing out…' : 'Sign out'}</Button></>}>
      {problem}
    </Dialog>
  )
}

export function RemoveServer({ server, onClose }: { server: McpServer; onClose: () => void }) {
  const { busy, send, problem } = useSending()
  const name = serverCalled(server)
  const signed = server.sign_in?.signed_in
  const go = () => send(() => coreSend<{ taken_back?: boolean; service?: string }>('DELETE', at(SERVERS, server.name)), ({ taken_back, service }) => {
    toast(`${name} is removed.${taken_back === false ? notTakenBack(service ? `https://${service.replace(/^https:\/\//, '')}` : undefined) : ''}`, undefined, 'task-done')
    refresh('/tools/'); onClose()
  })
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Remove ${name}?`}
      text={`Models are no longer offered its tools.${server.address ? signed ? ' Your sign-in is deleted here, and Demido asks them to take it back.' : server.headers?.length ? ' The key you gave is deleted from the vault.' : '' : ' The program itself stays on this computer.'}`}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="danger" disabled={busy} onClick={() => void go()}>{busy ? 'Removing…' : 'Remove'}</Button></>}>
      {problem}
    </Dialog>
  )
}

/* ───────── what it changed ───────── */

/** How many things a tool wants to be given, by name: what a person can compare. */
const givenTo = (t: ServerTool) => Object.keys((t.input_schema.properties ?? {}) as object)
function OneChange({ was, now }: { was?: ServerTool; now?: ServerTool }) {
  const t = now ?? was!
  const more = now && was ? givenTo(now).filter((k) => !givenTo(was).includes(k)) : [], less = now && was ? givenTo(was).filter((k) => !givenTo(now).includes(k)) : []
  const words = was && now && (was.description !== now.description || was.title !== now.title)
  return (
    <section className="tools__change">
      <h3 dir="auto">{titled(t)}<span className="d-badge">{!was ? 'New' : !now ? 'Gone' : 'Changed'}</span></h3>
      {words ? <dl><div><dt>Before</dt><dd dir="auto">{was.description || 'Nothing said'}</dd></div><div><dt>Now</dt><dd dir="auto">{now.description || 'Nothing said'}</dd></div></dl> : <p dir="auto">{t.description || 'It does not say what this is for.'}</p>}
      {more.length > 0 && <p className="tools__small">It wants more now: {more.join(', ')}.</p>}
      {less.length > 0 && <p className="tools__small">It wants no more: {less.join(', ')}.</p>}
      {was && now && !words && !more.length && !less.length && <p className="tools__small">How it is to be used changed, or what it says of itself. <button type="button" className="tools__link" onClick={() => void copyText(JSON.stringify({ before: was.input_schema, now: now.input_schema }, null, 2))}>Copy both</button></p>}
    </section>
  )
}

export function ChangedDialog({ server, onClose, onDone }: { server: McpServer; onClose: () => void; onDone: (name: string) => void }) {
  const { busy, send, problem } = useSending()
  const c = server.changed
  const tools = c?.tools ?? []
  const agree = () => send(() => coreSend<McpServer>('POST', `${at(SERVERS, server.name)}/agree`, { seen_at: c!.seen_at }), () => { toast(`${serverCalled(server)} is used as it is now.`, undefined, 'task-done'); onDone(server.name) })
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={`What ${serverCalled(server)} changed`} text="A tool you said yes to can become another. Read what it says now: these are the server’s words, and a model is given them."
      actions={<><Button onClick={onClose}>Not now</Button><Button variant="primary" disabled={busy || !c} onClick={() => void agree()}>Use it as it is now</Button></>}>
      <Some of={tools} first={30}>{(t) => <OneChange key={t.name} now={t} was={server.tools.find((o) => o.name === t.name)} />}</Some>
      {c?.instructions !== undefined && (
        <section className="tools__change"><h3>What it tells a model</h3><dl>{server.instructions && <div><dt>Before</dt><dd dir="auto">{server.instructions}</dd></div>}<div><dt>Now</dt><dd dir="auto">{c.instructions || 'Nothing any more'}</dd></div></dl></section>
      )}
      {!c && <Signal level="note">There is nothing more to look at: it is used as it is.</Signal>}
      {problem}
    </Dialog>
  )
}
