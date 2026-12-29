/* A program on this computer with a loop of its own (Claude Code, OpenCode): Demido's own copy of it, its accounts and how
   each is signed in, its models. Its use is held by its own plan, not by the limit here. */
import { useEffect, useState } from 'react'
import { ExternalLink, KeyRound, ListPlus, Package, Plus, Trash2 } from 'lucide-react'
import { dollars, downloadCopy, latestCopy, openCodeIntegrations, openCodeKey, openCodeOAuth, openCodeOAuthCancel, openCodeOAuthCode, openCodeOAuthState, openCodeRemove, removeCopy, stopDownload, type Attempt, type Integration, type Latest, type ProviderView } from '@/data/providers'
import { toast } from '@/data/toasts'
import { Brief, Button, Dialog, Glyph, Icon, Section, SettingRow, Signal, Skeleton, type MenuEntry } from '@/ui'
import { shortSize } from '@/ui/format'
import { Fact, FactList, Find, Fold } from '@/ui/list'
import { Main } from '@/ui/screen'
import { AccountDialog, Accounts, type Editing } from './accounts'
import { Chosen, ModelsDialog } from './choose'
import { Meter, programProblem, programReady, standing } from './parts'

/** Demido's own copy of a program: download it, update it, delete it. Nothing goes on the system. */
function OwnCopy({ p, onDelete }: { p: ProviderView; onDelete: () => void }) {
  const [latest, setLatest] = useState<Latest | null>(null)
  const maker = p.id === 'claude-code' ? 'Anthropic' : 'OpenCode’s package on npm'
  useEffect(() => {
    let alive = true
    latestCopy(p.id).then((l) => { if (alive) setLatest(l) }, () => {})
    return () => { alive = false }
  }, [p.id, p.copy?.version])
  const about = <p>Demido keeps a copy of {p.name} of its own: downloaded from {maker} when you ask, checked against its published checksum, and kept unchanged in Demido’s folder. Nothing is installed on your system, and none of your own settings, skills or plugins come with it. It does not update itself: Demido updates it.</p>
  const d = p.downloading
  const newer = latest && p.copy && latest.version !== p.copy.version ? latest : null
  return (
    <div className="d-settings">
      {d ? (
        <>
          <SettingRow icon={Package} label={`Downloading ${p.name}${d.version ? ` ${d.version}` : ''}`} desc={`From ${maker}.`} details={about}><Button size="sm" variant="ghost" onClick={() => void stopDownload(p.id)}>Stop</Button></SettingRow>
          <div className="prov-under"><Meter label="Downloaded" used={Math.round(d.done / 1e6)} limit={d.total ? Math.round(d.total / 1e6) : null} unit=" MB" /></div>
        </>
      ) : p.copy ? (
        <SettingRow icon={Package} label={`Demido’s own copy, ${p.copy.version}`} desc={newer ? `${newer.version} is out${newer.size ? `, ${shortSize(newer.size)}` : ''}.` : `${shortSize(p.copy.size)} on the disk. ${latest ? 'It is the newest.' : ''}`} details={about}>
          <Button size="sm" variant="ghost" onClick={onDelete}>Delete…</Button>
          {newer && <Button size="sm" onClick={() => void downloadCopy(p.id)}>Update</Button>}
        </SettingRow>
      ) : (
        <SettingRow icon={Package} label={`${p.name} is not here yet`} desc={`Demido downloads a copy of its own from ${maker}. Nothing is installed on your system.`} details={about}>
          <Button size="sm" variant="primary" onClick={() => void downloadCopy(p.id)}>Download{latest?.size ? ` · ${shortSize(latest.size)}` : ''}</Button>
        </SettingRow>
      )}
    </div>
  )
}

/** The providers OpenCode is signed in to, and signing it in to another (DECISIONS U46): asked of OpenCode's own
    server, which Demido starts in OpenCode's profile for a while. A key goes to OpenCode, never kept by Demido. */
function OpenCodeSignIns({ onClose }: { onClose: () => void }) {
  const [list, setList] = useState<Integration[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [find, setFind] = useState('')
  const [picked, setPicked] = useState<Integration | null>(null)
  const [key, setKey] = useState('')
  const [label, setLabel] = useState('')
  const [attempt, setAttempt] = useState<Attempt | null>(null)
  const [code, setCode] = useState('')
  const [busy, setBusy] = useState(false)
  useEffect(() => { openCodeIntegrations().then(setList, (e: Error) => setError(e.message)) }, [])
  // A sign-in in the browser that ends by itself: asked how it stands until it has.
  useEffect(() => {
    if (!attempt || !picked || attempt.code) return
    const timer = window.setInterval(() => {
      void openCodeOAuthState(picked.id, attempt.attempt).then((s) => {
        if (s.state === 'pending') return
        window.clearInterval(timer)
        setAttempt(null)
        if (s.state === 'complete') { toast(`OpenCode is signed in to ${picked.name}.`, undefined, 'task-done'); setPicked(null); void openCodeIntegrations().then(setList) } else toast(s.message ?? `The sign-in ${s.state === 'expired' ? 'ran out of time' : 'failed'}.`, undefined, 'task-failed')
      }, () => {})
    }, 2000)
    return () => window.clearInterval(timer)
  }, [attempt, picked])
  const act = async (f: () => Promise<unknown>) => {
    setBusy(true)
    try { await f() } catch (e) { toast((e as Error).message, undefined, 'task-failed') } finally { setBusy(false) }
  }
  const connected = (list ?? []).filter((i) => i.connections.length > 0)
  const words = find.trim().toLowerCase()
  const matches = words ? (list ?? []).filter((i) => i.methods.length > 0 && (i.name.toLowerCase().includes(words) || i.id.includes(words))).slice(0, 12) : []
  const keyWay = picked?.methods.find((m) => m.kind === 'key')
  const oauthWays = picked?.methods.filter((m) => m.kind === 'oauth' && m.id) ?? []
  const close = () => { if (attempt && picked) void openCodeOAuthCancel(picked.id, attempt.attempt).catch(() => {}); onClose() }
  return (
    <Dialog open onOpenChange={(o) => !o && close()} title={picked ? `OpenCode and ${picked.name}` : 'Providers in OpenCode'}
      text={picked ? undefined : <>OpenCode signs in to providers of its own and keeps the sign-in in its own profile. A key goes to OpenCode once; Demido keeps nothing of it. Their models then show under Choose models.</>}
      actions={<Button onClick={close}>Done</Button>}>
      <div className="prov-form">
        {error && <Signal level="caution">OpenCode did not say. {error}</Signal>}
        {!list && !error && <Skeleton rows={2} />}
        {list && connected.length === 0 && !picked && <p className="prov-note">It is signed in to none yet: it has its own free models.</p>}
        {connected.length > 0 && !picked && (
          <ul className="prov-lines">
            {connected.flatMap((i) => i.connections.map((c) => (
              <li key={c.id}><span>{i.name}</span><small>{c.label || (c.method === 'key' ? 'API key' : c.method === 'environment' ? 'from a variable' : c.method)}</small>
                {c.method !== 'environment' && <Button size="sm" variant="ghost" disabled={busy} onClick={() => void act(async () => { setList(await openCodeRemove(i.id, c.id)); toast(`OpenCode is signed out of ${i.name}.`, undefined, 'task-done') })}>Sign out</Button>}</li>
            )))}
          </ul>
        )}
        {list && !picked && (
          <>
            <Find main={false} value={find} onChange={setFind} label="Find a provider" placeholder="OpenRouter, OpenAI, GitHub Copilot…" />
            {matches.length > 0 && <ul className="prov-lines">{matches.map((i) => <li key={i.id}><span>{i.name}</span>{i.connections.length > 0 && <small>signed in</small>}<Button size="sm" onClick={() => { setPicked(i); setFind('') }}>Sign in…</Button></li>)}</ul>}
            {words && matches.length === 0 && <p className="prov-note">OpenCode knows no provider by that name that it can sign in to here.</p>}
          </>
        )}
        {picked && !attempt && (
          <>
            {keyWay && (
              <form className="prov-form" onSubmit={(e) => { e.preventDefault(); void act(async () => { setList(await openCodeKey(picked.id, key, label || undefined)); toast(`OpenCode is signed in to ${picked.name}.`, undefined, 'task-done'); setPicked(null); setKey(''); setLabel('') }) }}>
                <input className="d-input d-input--mono" type="password" autoComplete="off" spellCheck={false} placeholder={`Your ${picked.name} API key`} aria-label="API key" value={key} onChange={(e) => setKey(e.target.value)} />
                <input className="d-input" placeholder="Your own name for it, if you like" aria-label="Its name" value={label} onChange={(e) => setLabel(e.target.value)} />
                <div><Button type="submit" variant="primary" disabled={busy || !key.trim()}>{busy ? 'A moment…' : 'Sign in with the key'}</Button></div>
              </form>
            )}
            {oauthWays.map((m) => <div key={m.id}><Button disabled={busy} onClick={() => void act(async () => setAttempt(await openCodeOAuth(picked.id, m.id!)))}><Icon icon={ExternalLink} size="sm" />{m.label ?? 'Sign in in the browser'}</Button></div>)}
            <div><Button variant="ghost" onClick={() => setPicked(null)}>Back</Button></div>
          </>
        )}
        {picked && attempt && (
          <>
            <p>{attempt.instructions}</p>
            <div><a className="d-button d-button--sm" href={attempt.url} target="_blank" rel="noreferrer noopener"><Icon icon={ExternalLink} size="sm" />Open {picked.name}’s page</a></div>
            {attempt.code || attempt.paste ? (
              <form className="prov-line" onSubmit={(e) => { e.preventDefault(); void act(async () => { await openCodeOAuthCode(picked.id, attempt.attempt, code); setAttempt(null); setPicked(null); setCode(''); toast(`OpenCode is signed in to ${picked.name}.`, undefined, 'task-done'); setList(await openCodeIntegrations()) }) }}>
                <input className="d-input" placeholder={attempt.code ? 'The code the page shows' : 'Or the address the browser ended at'} aria-label="The code" value={code} onChange={(e) => setCode(e.target.value)} />
                <Button type="submit" variant="primary" disabled={busy || !code.trim()}>Done</Button>
              </form>
            ) : <p className="prov-note"><Glyph name="task-running" busy /> Waiting for the sign-in to end…</p>}
            <div><Button variant="ghost" onClick={() => { void openCodeOAuthCancel(picked.id, attempt.attempt).catch(() => {}); setAttempt(null) }}>Cancel</Button></div>
          </>
        )}
      </div>
    </Dialog>
  )
}

export function ProgramMain({ p }: { p: ProviderView }) {
  const [signIns, setSignIns] = useState(false)
  const [choosing, setChoosing] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const [editing, setEditing] = useState<Editing | null>(null)
  const here = Boolean(p.program?.path)
  const problem = programProblem(p)
  const signIn = p.takes_accounts && here && p.accounts.length === 0
  const menu: MenuEntry[] = [
    { label: 'Choose models…', lead: <Icon icon={ListPlus} size="sm" />, disabled: !here, onSelect: () => setChoosing(true) },
    ...(p.takes_accounts ? [{ label: 'Add an account…', lead: <Icon icon={Plus} size="sm" />, disabled: !here, onSelect: () => setEditing({ mode: 'add' }) } as MenuEntry] : []),
    ...(p.id === 'opencode' ? [{ label: 'Providers in OpenCode…', lead: <Icon icon={KeyRound} size="sm" />, disabled: !here, onSelect: () => setSignIns(true) } as MenuEntry] : []),
    ...(p.copy ? [{ kind: 'sep' } as MenuEntry, { label: 'Delete the copy…', lead: <Icon icon={Trash2} size="sm" />, danger: true, onSelect: () => setDeleting(true) } as MenuEntry] : []),
  ]
  return (
    <Main title={p.name} menu={menu} sub={standing(p)}
      actions={here ? <Button size="sm" variant={signIn ? undefined : 'primary'} onClick={() => setChoosing(true)}>Choose models…</Button> : undefined}>
      <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
        <Brief text={p.note} />
        {problem && <Signal level="caution">{problem}</Signal>}
        <OwnCopy p={p} onDelete={() => setDeleting(true)} />
        {p.takes_accounts && here && (
          <Section title="Accounts" action={p.accounts.length ? <Button size="sm" onClick={() => setEditing({ mode: 'add' })}><Icon icon={Plus} size="sm" />Add an account</Button> : undefined}
            about={<p>Each account signs in on Anthropic’s own page, with your Claude plan’s account; Demido never sees or keeps the login. A session uses the default unless you pick another in its header.</p>}>
            {p.accounts.length ? <Accounts p={p} onEdit={setEditing} />
              : <div className="d-settings"><SettingRow icon={KeyRound} label="Nobody is signed in" desc="Opens Anthropic’s own sign-in page. Demido never sees the login."><Button size="sm" variant="primary" onClick={() => setEditing({ mode: 'add' })}>Sign in to Claude</Button></SettingRow></div>}
          </Section>
        )}
        {p.id === 'opencode' && here && (
          <div className="d-settings"><SettingRow icon={KeyRound} label="Providers in OpenCode" desc="It has free models of its own. Signed in to a provider, it has that provider’s too."><Button size="sm" onClick={() => setSignIns(true)}>Sign in…</Button></SettingRow></div>
        )}
        {p.chosen.length > 0 && <Section title="Models for sessions"><Chosen p={p} /></Section>}
      </div></div>
      {signIns && <OpenCodeSignIns onClose={() => setSignIns(false)} />}
      {choosing && <ModelsDialog p={p} onClose={() => setChoosing(false)} />}
      {editing && <AccountDialog p={p} editing={editing} where="" onClose={() => setEditing(null)} />}
      {deleting && (
        <Dialog open onOpenChange={(o) => !o && setDeleting(false)} title={`Delete Demido’s copy of ${p.name}?`}
          text={p.takes_accounts ? 'Its accounts’ profiles, with their settings and logins, are kept: downloaded again, it finds them.' : 'Its profile, with its settings, is kept: downloaded again, it finds it.'}
          actions={<><Button onClick={() => setDeleting(false)}>Keep it</Button><Button variant="danger" onClick={() => { setDeleting(false); void removeCopy(p.id) }}>Delete the copy</Button></>} />
      )}
    </Main>
  )
}

export function ProgramDetails({ p }: { p: ProviderView }) {
  return (
    <>
      <Fold id="providers.month" title="This month">
        <FactList>
          <Fact name="Its own count">{p.spent_usd > 0 ? dollars(p.spent_usd) : 'nothing said'}</Fact>
          <Fact name="Held by">its own plan</Fact>
        </FactList>
      </Fold>
      <Fold id="providers.about" title="About it">
        <FactList>
          <Fact name="State">{programReady(p) ? 'ready' : 'not ready'}</Fact>
          <Fact name="Version">{p.program?.version ?? p.copy?.version ?? 'none here'}</Fact>
          {p.copy && <Fact name="Size">{shortSize(p.copy.size)}</Fact>}
          {p.copy && <Fact name="Checked against">{`the ${p.copy.checked}`}</Fact>}
          {p.copy && <Fact name="Kept in" title={p.copy.path}>{p.copy.path.split(/[\\/]/).filter(Boolean).at(-1)}</Fact>}
          <Fact name="Runs">on this computer</Fact>
          <Fact name="Settings">{p.takes_accounts ? 'its own, for each account' : 'its own'}</Fact>
        </FactList>
      </Fold>
    </>
  )
}
