/* Version and updates (DECISIONS F10 to F13, F21 to F23).
   The version is always on screen, at the foot of the navigation, with a dot when a newer one is offered. This screen
   holds the rest: what is offered on the person's channel and what is new in it, installing it where this Demido
   installs by itself (a server from a release's folder), what the desktop app or git does where it does not, the
   other parts Demido downloaded, and how updates behave. Everything here is the core's: nothing is made up. */
import { useContext, useEffect } from 'react'
import { create } from 'zustand'
import { NavLink, useNavigate } from 'react-router'
import { ExternalLink, RefreshCw } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { coreGet, coreSend, onCoreEvent, onMissed } from '@/data/core'
import { setSetting, toast, useSetting } from '@/data/store'
import { Button, Facts, Glyph, Icon, Page, RailSide, Section, Select, Signal, Switch, Tip } from '@/ui'

/** This build's version, when the core has not said yet. */
export const VERSION = '0.1.0'

interface Offer { version: string; notes: string; date: string | null; prerelease: boolean; page: string; installable: boolean }
interface Installing { version: string; step: 'downloading' | 'checking' | 'unpacking' | 'replacing' | 'restarting'; done: number; total: number }
interface UpdatesNow {
  version: string; channel: 'stable' | 'beta'; check: boolean; auto: boolean
  how: 'itself' | 'desktop' | 'development' | 'unsigned' | 'elsewhere'; why_not: string | null
  checking: boolean; checked_at: number | null; offered: Offer | null; installing: Installing | null; problem: string | null; before: string | null; answering: boolean
}

const useUpdates = create<{ now: UpdatesNow | null; error: string | null }>(() => ({ now: null, error: null }))
async function read() {
  try { useUpdates.setState({ now: await coreGet<UpdatesNow>('/updates'), error: null }) } catch (e) { useUpdates.setState({ error: (e as Error).message }) }
}
let watching = false
/** Reads the core's state once, and again whenever it changes. */
function watch() {
  if (watching) return
  watching = true
  void read()
  onCoreEvent('updates.changed', () => void read())
  for (const kind of ['updates.checked', 'updates.installed', 'setting.changed']) onCoreEvent(kind, () => void read())
  onMissed(() => void read())
}
async function checkNow() {
  try { useUpdates.setState({ now: await coreSend<UpdatesNow>('POST', '/updates/check') }) } catch (e) { toast(`Could not look for updates. ${(e as Error).message}`, undefined, 'task-failed') }
}
async function install(version: string) {
  try {
    useUpdates.setState({ now: await coreSend<UpdatesNow>('POST', '/updates/install') })
    toast(`Installing Demido ${version}. Demido starts again when it is in place, and this page comes back then.`)
    // The server stops and starts again: the page is read again once it answers as the new version.
    const asked = Date.now()
    const again = async () => {
      try {
        const health = await fetch('/api/v1/health').then((r) => r.json() as Promise<{ version: string }>)
        if (health.version === version) return location.reload()
      } catch { /* not answering yet */ }
      if (Date.now() - asked < 120_000) setTimeout(() => void again(), 1500)
    }
    setTimeout(() => void again(), 1500)
  } catch (e) {
    toast(`Not installed. ${(e as Error).message}`, undefined, 'task-failed')
    void read()
  }
}

const WHEN = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })
const DAY = new Intl.DateTimeFormat(undefined, { dateStyle: 'long' })
const sizeOf = (n: number) => (n < 1e6 ? `${(n / 1e3).toFixed(0)} kB` : `${(n / 1e6).toFixed(1)} MB`)
const STEPS: Record<Installing['step'], string> = { downloading: 'Downloading', checking: 'Checking it against the project’s key', unpacking: 'Unpacking', replacing: 'Putting it in place', restarting: 'Starting again' }

/** The version, at the foot of the navigation. One press from the Updates screen. */
function RailVersion() {
  useEffect(watch, [])
  const now = useUpdates((s) => s.now)
  const version = now?.version ?? VERSION
  const next = now?.offered?.version
  return (
    <Tip side={useContext(RailSide)} label={next ? `Version ${next} is offered` : `Demido Studio ${version}`}>
      <NavLink to="/updates" className="app-rail__version" aria-label={`Demido Studio ${version}${next ? `, version ${next} is offered` : ''}`}>
        {/* A pre-release's name (0.1.0-rehearsal.9) is wider than the dock: the dock shows its version, the tip all of it. */}
        <span className="d-mono">{version.split(/[-+]/)[0]}</span>
        {next && <span className="app-rail__dot" />}
      </NavLink>
    </Tip>
  )
}

function OpenUpdates() {
  const navigate = useNavigate()
  return <Button onClick={() => navigate('/updates')}>Open Updates</Button>
}

/** What this Demido does with an offered version, by how it is updated. */
function HowItInstalls({ now, offer }: { now: UpdatesNow; offer: Offer }) {
  if (now.how === 'itself' && !now.why_not && offer.installable) {
    return (
      <Button variant="primary" size="sm" disabled={Boolean(now.installing) || now.answering} onClick={() => void install(offer.version)}>
        {now.answering ? 'Waits for the answer under way' : 'Install and start again'}
      </Button>
    )
  }
  return <a className="d-button d-button--sm d-button--ghost" href={offer.page} target="_blank" rel="noopener noreferrer"><Icon icon={ExternalLink} size="sm" />Its release page</a>
}

function UpdatesPage() {
  useEffect(watch, [])
  const { now, error } = useUpdates()
  const check = useSetting('updates.check', true)
  const auto = useSetting('updates.auto', false)
  const channel = useSetting<string>('updates.channel', 'stable')
  const navigate = useNavigate()
  const runtime = useParts()
  if (!now) {
    return <Page narrow title="Updates" lead="Your version, what is newer, and the parts Demido downloaded.">{error ? <Signal level="caution">{error}</Signal> : <p className="d-text-secondary"><Glyph name="task-running" busy /> Reading…</p>}</Page>
  }
  const offer = now.offered
  const i = now.installing
  const details = `Demido Studio ${now.version}\nChannel: ${now.channel}\nUpdated: ${now.how}\nWindow: ${navigator.userAgent}`
  return (
    <Page narrow title="Updates" lead="Your version, what is newer, and the parts Demido downloaded."
      actions={<Button disabled={now.checking || Boolean(i)} onClick={() => void checkNow()}><Icon icon={RefreshCw} />{now.checking ? 'Looking…' : 'Look now'}</Button>}>
      <div className="d-card"><div className="d-card__body app-stack">
        <div className="app-row">
          <Glyph name={now.checking || i ? 'task-running' : offer ? 'task-needs-input' : 'task-done'} tone={offer ? 'caution' : undefined} size="1.5rem" />
          <div className="app-stack" style={{ gap: 0, flex: 1 }}>
            <span className="d-type-title-3">Demido Studio {now.version}</span>
            <span className="d-type-caption d-text-secondary">{now.channel === 'beta' ? 'Beta channel' : 'Stable channel'} · {now.checked_at ? `last looked ${WHEN.format(now.checked_at)}` : 'not looked yet since it started'}</span>
          </div>
        </div>
        {now.problem && <Signal level="caution">{now.problem}</Signal>}
        {!offer && !now.checking && now.checked_at && !now.problem && <p className="d-text-secondary">You have the newest version on the {now.channel} channel.</p>}
        {offer && (
          <>
            <Signal level="note" actions={<HowItInstalls now={now} offer={offer} />}>
              Version {offer.version}{offer.prerelease ? ' (a pre-release)' : ''} is offered{offer.date ? `, released ${DAY.format(new Date(offer.date))}` : ''}.{' '}
              {now.how === 'itself' && !now.why_not && offer.installable
                ? (now.answering ? 'A session is being answered: it installs once that is done.' : 'It is checked against the project’s key before anything is replaced, and Demido starts again as it was started.')
                : now.how === 'itself' && !offer.installable ? 'Its release has no package for this system that Demido installs by itself.' : now.why_not}
            </Signal>
            {i && (
              <div className="app-stack" style={{ gap: 'var(--d-space-6)' }}>
                <div className="d-meter d-meter--lg" role="meter" aria-valuenow={i.total ? Math.round((i.done / i.total) * 100) : 0} aria-valuemin={0} aria-valuemax={100} aria-label={`Installing ${i.version}`}>
                  <span style={{ '--d-meter': `${i.total ? Math.round((i.done / i.total) * 100) : i.step === 'downloading' ? 5 : 100}%` } as React.CSSProperties} />
                </div>
                <span className="d-type-caption d-text-secondary">{STEPS[i.step]}{i.step === 'downloading' && i.done ? `: ${sizeOf(i.done)}${i.total ? ` of ${sizeOf(i.total)}` : ''}` : '…'}</span>
              </div>
            )}
            {offer.notes.trim() && (
              <div>
                <p className="d-list__label" style={{ paddingInline: 0 }}>What is new in {offer.version}</p>
                <p className="d-prose" style={{ margin: 0, whiteSpace: 'pre-wrap' }}>{offer.notes.trim()}</p>
              </div>
            )}
          </>
        )}
        {!offer && now.why_not && <p className="d-type-caption d-text-secondary">{now.why_not}</p>}
        {now.before && <p className="d-type-caption d-text-secondary">Version {now.before}, from before the last update, is kept in Demido’s folder until the next one.</p>}
      </div></div>

      <Section title="The other parts" hint="Each comes from the people who make it, and is updated where it is managed.">
        <div className="d-card"><div className="d-card__body">
          <table className="app-table">
            <thead><tr><th>Part</th><th>You have</th><th /></tr></thead>
            <tbody>
              <tr><td>The runtime for models on this computer<br /><span className="d-type-caption d-text-tertiary">llama.cpp’s releases on GitHub</span></td><td className="d-mono">{runtime.runtime ?? <span className="d-text-tertiary">none</span>}</td><td style={{ textAlign: 'end', paddingInlineEnd: 0 }}><Button size="sm" onClick={() => navigate('/models')}>In Models</Button></td></tr>
              <tr><td>The browser a model drives<br /><span className="d-type-caption d-text-tertiary">Chrome for Testing, from Google</span></td><td className="d-mono">{runtime.browser ?? <span className="d-text-tertiary">none</span>}</td><td style={{ textAlign: 'end', paddingInlineEnd: 0 }}><Button size="sm" onClick={() => navigate('/browser')}>In Browser</Button></td></tr>
              <tr><td>Tools<br /><span className="d-type-caption d-text-tertiary">Each from its own publisher, signed</span></td><td className="d-text-secondary">updated in Tools</td><td style={{ textAlign: 'end', paddingInlineEnd: 0 }}><Button size="sm" onClick={() => navigate('/tools')}>In Tools</Button></td></tr>
            </tbody>
          </table>
        </div></div>
      </Section>

      <Section title="How updates behave">
        <div className="d-settings">
          <div className="d-setting"><div className="d-setting__text"><span className="d-setting__label">Look for updates</span><span className="d-setting__desc">Asks the project’s releases on GitHub a while after Demido starts and once a day: one small request, which tells GitHub this computer’s address.</span></div><div className="d-setting__control"><Switch label="Look for updates" checked={check} onChange={(v) => setSetting('updates.check', v)} /></div></div>
          <div className="d-setting"><div className="d-setting__text"><span className="d-setting__label">Install updates by itself</span><span className="d-setting__desc">Installs a version it found once no session is being answered, and starts again. Off: Demido tells you and waits.</span></div><div className="d-setting__control"><Switch label="Install updates by itself" checked={auto} onChange={(v) => setSetting('updates.auto', v)} /></div></div>
          <div className="d-setting"><div className="d-setting__text"><span className="d-setting__label">Channel</span><span className="d-setting__desc">Stable: finished versions. Beta: pre-releases too, earlier, with rough edges.</span></div><div className="d-setting__control" style={{ width: '12rem' }}><Select label="Channel" value={channel} onChange={(v) => setSetting('updates.channel', v)} options={[{ value: 'stable', label: 'Stable' }, { value: 'beta', label: 'Beta' }]} /></div></div>
        </div>
      </Section>

      <Section title="About">
        <div className="d-card"><div className="d-card__body app-stack">
          <Facts rows={[['Version', now.version], ['How it is updated', now.how === 'itself' ? 'By itself, from the project’s releases' : now.how === 'desktop' ? 'By the desktop app' : now.how === 'development' ? 'Built from the source: with git' : now.how === 'unsigned' ? 'Not at all: built without the release key' : 'No release for this system'], ['Licence', 'GPL-3.0-or-later'], ['On a server, without a window', 'demido update']]} />
          <div className="app-row">
            <Button size="sm" onClick={() => { navigator.clipboard?.writeText(details).then(() => toast('Details copied. Paste them into a bug report.'), () => toast(details)) }}>Copy details for a bug report</Button>
          </div>
        </div></div>
      </Section>
    </Page>
  )
}

/** The versions of the other parts Demido downloaded, as the core has them. */
function useParts(): { runtime: string | null; browser: string | null } {
  const parts = useUpdatesParts()
  useEffect(() => {
    coreGet<{ installed: { name: string; version: string | null }[] }>('/runtime').then((r) => useUpdatesParts.setState({ runtime: r.installed.map((b) => b.version ?? b.name).join(', ') || null }), () => {})
    coreGet<{ kept: { version: string } | null }>('/browser').then((b) => useUpdatesParts.setState({ browser: b.kept?.version ?? null }), () => {})
  }, [])
  return parts
}
const useUpdatesParts = create<{ runtime: string | null; browser: string | null }>(() => ({ runtime: null, browser: null }))

export const feature: Feature = {
  id: 'updates', title: 'Updates', icon: RefreshCw, group: 'system', order: 6, path: 'updates', Page: UpdatesPage,
  // No entry of its own among the screens: the version at the foot of the navigation leads here.
  nav: [],
  rail: RailVersion,
  settings: [
    {
      id: 'updates', title: 'Updates', order: 9,
      settings: [
        { id: 'updates.check', type: 'switch', label: 'Look for updates', desc: 'A while after Demido starts, and once a day.', default: true },
        { id: 'updates.auto', type: 'switch', label: 'Install updates by itself', desc: 'Once no session is being answered.', default: false, details: 'Default off: Demido tells you a version is offered and waits. On: it installs it by itself once no session is being answered, and starts again. Either way it is checked against the project’s key first, and a running session is never interrupted.' },
        { id: 'updates.channel', type: 'select', label: 'Update channel', desc: 'Which versions you are offered.', default: 'stable', options: [{ value: 'stable', label: 'Stable' }, { value: 'beta', label: 'Beta' }] },
        { id: 'updates.open', type: 'custom', label: 'This version', desc: 'What is offered, what is new, and the other parts are on the Updates screen.', default: null, Control: OpenUpdates, action: true },
      ],
    },
  ],
}
