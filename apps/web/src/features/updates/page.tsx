/* Updates (DECISIONS F10 to F13, F21 to F23): this version and what is newer, the other parts Demido downloaded, how
   updates behave, what this Demido is, and the parts it is made with, each a place at the left. Everything here is the core's. */
import { useEffect, useRef, useState, type ReactNode } from 'react'
import { useLocation, useNavigate } from 'react-router'
import { Boxes, CalendarClock, Copy, Cpu, Download, ExternalLink, FlaskConical, Globe, History, Info, RefreshCw, Scale, Settings2, Tag, Terminal, Wrench } from 'lucide-react'
import { Command } from '@/app/command'
import { useCore } from '@/data/core'
import { useCoreData } from '@/data/read'
import { setSetting, useSetting } from '@/data/settings'
import { Button, Dialog, Glyph, Icon, Section, Select, SettingRow, Signal, Skeleton, Switch } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { longTime, shortTime } from '@/ui/format'
import { List, Place } from '@/ui/list'
import { Prose } from '@/ui/prose'
import { Main, Screen, Side } from '@/ui/screen'
import { MadeWith } from './made-with'
import { checkNow, goBack, install, readUpdates, useUpdates, watchUpdates, type UpdatesNow } from './store'
import { installs, partOf, plainNotes, standing, versionName } from './words'
import './updates.css'

type At = 'version' | 'behaviour' | 'parts' | 'about' | 'made-with'
const PLACES: { id: At; name: string; icon: typeof Tag }[] = [
  { id: 'version', name: 'This version', icon: RefreshCw },
  { id: 'behaviour', name: 'How it updates', icon: Settings2 },
  { id: 'parts', name: 'Other parts', icon: Boxes },
  { id: 'about', name: 'About', icon: Info },
  { id: 'made-with', name: 'Made with', icon: Scale },
]
const HOW: Record<UpdatesNow['how'], string> = { itself: 'By itself, from the project’s releases', desktop: 'With the desktop app, from its tray', development: 'Built from the source: with git', unsigned: 'Not at all: built without the project’s release key', elsewhere: 'The project makes no release for this system' }

export function UpdatesPage() {
  useEffect(watchUpdates, [])
  const go = useNavigate()
  const { now, error } = useUpdates()
  const word = useLocation().pathname.replace(/^\/?updates\/?/, '').replace(/\/$/, '')
  const [first, ...rest] = word.split('/')
  const asked = PLACES.find((p) => p.id === first)?.id
  const at = asked ?? 'version'
  const last = useRef<string>(asked ?? 'first')
  if (asked) last.current = asked
  return (
    <Screen name="updates" place={last.current} start={asked ? 'main' : 'list'}>
      <Side icon={RefreshCw} title="Updates">
        <List label="Updates">
          {PLACES.map((p) => <Place key={p.id} icon={p.icon} name={p.name} current={at === p.id} onSelect={() => go(`/updates/${p.id}`)} count={p.id === 'version' && now?.offered ? 'New' : undefined} tone="accent" />)}
        </List>
      </Side>
      {at === 'made-with' ? <MadeWith part={decodeURIComponent(rest.join('/'))} /> : at === 'behaviour' ? <Behaviour /> : at === 'parts' ? <Parts /> : !now ? (
        <Page title={PLACES.find((p) => p.id === at)!.name}>
          {error ? <Signal level="caution" actions={<Button size="sm" onClick={() => void readUpdates()}>Try again</Button>}>How updates stand could not be read. {error}</Signal> : <Skeleton rows={3} lead />}
        </Page>
      ) : at === 'about' ? <About now={now} /> : <Version now={now} />}
    </Screen>
  )
}

function Page({ title, sub, actions, children }: { title: string; sub?: ReactNode; actions?: ReactNode; children: ReactNode }) {
  return <Main title={title} sub={sub} actions={actions}><div className="app-page"><div className="app-page__inner app-page__inner--narrow">{children}</div></div></Main>
}

function Version({ now }: { now: UpdatesNow }) {
  const s = standing(now)
  const { offered: o, installing: i } = now
  const here = installs(now)
  const notes = o ? plainNotes(o.notes) : ''
  const [back, setBack] = useState(false)
  const part = i && partOf(i)
  const goesBack = Boolean(i && now.before?.version === i.version)
  return (
    <Page title="This version" sub={<span className="d-mono">{versionName(now.version)}</span>} actions={<Button size="sm" variant="ghost" disabled={now.checking || Boolean(i)} onClick={() => void checkNow()}><Icon icon={RefreshCw} size="sm" />{now.checking ? 'Looking…' : 'Look now'}</Button>}>
      <section className="d-card upd" aria-label="How it stands">
        <Glyph name={s.glyph} busy={s.busy} tone={s.tone} size="1.5rem" />
        <div className="upd__text">
          <h2 className="d-type-title-3" role="status">{s.title}</h2>
          {s.text && <p>{s.text}</p>}
          {i && <div className="d-meter d-meter--lg" role="progressbar" aria-label={s.title} aria-valuemin={0} aria-valuemax={100} aria-valuenow={part === null ? undefined : Math.floor(part)} data-indeterminate={part === null ? '' : undefined}><span style={{ '--d-meter': `${part ?? 0}%` } as React.CSSProperties} /></div>}
          <p className="upd__when">You have version {versionName(now.version)}, from the {now.channel} channel. {now.checked_at ? <span title={longTime(now.checked_at)}>Last looked {shortTime(now.checked_at)}.</span> : ''}</p>
        </div>
        {i?.step === 'waiting' && <div className="upd__do"><Button onClick={() => void (goesBack ? goBack : install)(i.version, true)}>Do not wait</Button></div>}
        {o && !i && (
          <div className="upd__do">
            {here
              ? <Button variant="primary" onClick={() => void install(o.version)}>Install and start again</Button>
              : <a className="d-button" href={o.page} target="_blank" rel="noopener noreferrer"><Icon icon={ExternalLink} size="sm" />Its page</a>}
          </div>
        )}
      </section>
      {now.problem && <Signal level="caution">{now.problem}</Signal>}

      {o && here && (
        <Section title="While it installs">
          <ul className="upd-list">
            <li>You can go on working while it downloads. Then Demido starts again, which takes a moment, and this window comes back by itself.</li>
            <li>What you typed and have not sent stays.</li>
            <li>An answer begun meanwhile is let finish before Demido starts again. A call ends then.</li>
          </ul>
        </Section>
      )}
      {o && (
        <Section title={`New in ${versionName(o.version)}`} hint={[o.prerelease ? 'Not finished yet: a version to try' : null, o.date ? shortTime(new Date(o.date).getTime()) : null].filter(Boolean).join(' · ') || undefined}
          action={here ? <a className="d-button d-button--sm d-button--ghost" href={o.page} target="_blank" rel="noopener noreferrer"><Icon icon={ExternalLink} size="sm" />Its page</a> : undefined}>
          {notes ? <div className="upd-notes"><Prose text={notes} /></div> : <p className="upd-note">Its makers wrote nothing about it.</p>}
        </Section>
      )}
      {here && (
        <Section title="If it goes wrong">
          <ul className="upd-list">
            <li>If the download is broken or not the project’s, or the new version cannot start here, nothing is changed.</li>
            <li>If it does not come up once it is in place, the version before comes back by itself, with your data as it was, and Demido says so here.</li>
            <li>If you would rather have the version before, you can go back to it here until the next update.</li>
          </ul>
        </Section>
      )}
      {now.before && (
        <div className="d-settings"><SettingRow icon={History} label={`Version ${versionName(now.before.version)} is kept`} desc="The one before the last update, until the next one. If this version gives you trouble, go back to it."><Button size="sm" disabled={Boolean(i)} onClick={() => setBack(true)}>Go back…</Button></SettingRow></div>
      )}
      {back && now.before && (
        <Dialog open onOpenChange={setBack} title={`Go back to version ${versionName(now.before.version)}?`}
          text={`Demido starts again as that version, once nothing is being answered. ${now.before.loses_since ? `It cannot read your data as it is now, and gets the copy from ${longTime(now.before.loses_since)}: sessions, settings and all else written since then are not in it. They are kept in a file beside it.` : 'Your data stays as it is.'}`}
          actions={<><Button onClick={() => setBack(false)}>Stay</Button><Button variant={now.before.loses_since ? 'danger' : 'primary'} onClick={() => { setBack(false); void goBack(now.before!.version) }}>Go back</Button></>} />
      )}
    </Page>
  )
}

function Behaviour() {
  const check = useSetting('updates.check', true)
  const auto = useSetting('updates.auto', false)
  const channel = useSetting<string>('updates.channel', 'stable')
  return (
    <Page title="How it updates">
      <div className="d-settings">
        <SettingRow icon={CalendarClock} label="Look for updates" desc="Ten minutes after Demido starts, and then once a day: one small question to GitHub, which sees this computer’s address."><Switch label="Look for updates" checked={check} onChange={(v) => setSetting('updates.check', v)} /></SettingRow>
        <SettingRow icon={Download} label="Install updates by itself" desc="When no session is being answered. Demido starts again then. Off: it tells you, and waits."><Switch label="Install updates by itself" checked={auto} onChange={(v) => setSetting('updates.auto', v)} /></SettingRow>
        <SettingRow icon={FlaskConical} wide label="Channel" desc="Stable: finished versions. Beta: earlier, with rough edges."><Select label="Channel" value={channel} onChange={(v) => setSetting('updates.channel', v)} options={[{ value: 'stable', label: 'Stable' }, { value: 'beta', label: 'Beta' }]} /></SettingRow>
      </div>
    </Page>
  )
}

/** What Demido downloaded besides itself: from whom, which version is here, and where it is updated. */
function Parts() {
  const go = useNavigate()
  const on = useCore().state === 'ready'
  const runtime = useCoreData<{ installed: { name: string; version: string | null }[] }>('/runtime', on)
  const browser = useCoreData<{ kept: { version?: string } | null }>('/browser', on)
  const have = (read: { error: string | null; data: unknown }, version: string | undefined) => (read.error ? 'Could not be read' : !read.data ? 'Looking…' : version ? `You have ${version}` : 'Not here yet')
  const part = (icon: typeof Cpu, label: string, from: string, is: string, to: string, where: string) => (
    <SettingRow icon={icon} label={label} desc={<>{is} · {from}</>}><Button size="sm" onClick={() => go(to)}>Open {where}</Button></SettingRow>
  )
  return (
    <Page title="Other parts">
      <p className="upd-note">Each comes from the people who make it, and is updated where it is used.</p>
      <div className="d-settings">
        {part(Cpu, 'The program that runs models here', 'llama.cpp’s releases on GitHub', have(runtime, runtime.data?.installed.map((b) => b.name).join(', ')), '/models/runtime', 'Models')}
        {part(Globe, 'The built-in browser', 'Chrome for Testing, by Google', have(browser, browser.data?.kept?.version), '/browser', 'Browser')}
        {part(Wrench, 'Tools', 'each from its own maker, signed', 'Updated one by one', '/tools', 'Tools')}
      </div>
    </Page>
  )
}

function About({ now }: { now: UpdatesNow }) {
  const go = useNavigate()
  const details = `Demido Studio ${now.version}\nChannel: ${now.channel}\nUpdated: ${now.how}\nWindow: ${navigator.userAgent}`
  return (
    <Page title="About" sub="Demido Studio" actions={<Button size="sm" onClick={() => void copyText(details, 'Details copied. Paste them into a bug report.')}><Icon icon={Copy} size="sm" />Copy for a bug report</Button>}>
      <div className="d-settings">
        <SettingRow icon={Tag} label="Version"><span className="d-mono upd-value">{versionName(now.version)}</span></SettingRow>
        <SettingRow icon={RefreshCw} label="How it is updated" desc={HOW[now.how]} />
        <SettingRow icon={Terminal} label="On a server, without a window"><Command>demido update</Command></SettingRow>
        <SettingRow icon={Scale} label="Licence" desc="GPL-3.0-or-later: free software, made with parts of other people’s"><Button size="sm" onClick={() => go('/updates/made-with')}>Read them</Button></SettingRow>
      </div>
    </Page>
  )
}
