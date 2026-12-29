/* WhatsApp, Telegram and Discord, each with its own entry in the navigation (DECISIONS G12 to G16; research note 32).

   What is built is the services' own allowed way, a bot: the person makes one, gives Demido its token, and pairs
   it by sending it a code; from then on what they write to it from the chat app goes into a session of its own,
   and the answer comes back there. Nobody else is answered. Every message the bot got and sent is shown here.
   The person's own account, linked behind a warning, is the other tab (linked.tsx, G17 to G21). */
import { useEffect, useState } from 'react'
import { Navigate, Route, Routes, useNavigate, useParams } from 'react-router'
import { Bot, CircleAlert, CircleHelp, ExternalLink, KeyRound, MessagesSquare, Trash2, type LucideIcon } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { coreSend, onCoreEvent } from '@/data/core'
import { useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Glyph, Icon, Page, Section, Segmented, Signal } from '@/ui'
import { YourAccount, type LinkedAccount } from './linked'
import { StandingLine, StandingMark, useAway, useStandings, type Standing } from './standing'
import { SERVICES, type Service } from './services'

interface KeyFacts { ends_with: string; kept_in: 'keyring' | 'file' }
interface CoreBot { id: string; service: string; name: string; code: string | null; owner: string | null; owner_name: string | null; session_id: string | null; token: KeyFacts | null; running: boolean; problem: string | null; connection: Standing | null; created_at: number }
interface Said { bot: string; chat: string; way: 'in' | 'out'; from: string; text: string; state: 'answered' | 'ignored' | 'paired' | 'sent' | 'failed' | 'unknown'; at: number }

/** What became of a message, where that is not plain. */
const BECAME: Partial<Record<Said['state'], { text: string; icon?: LucideIcon; tone?: string }>> = {
  ignored: { text: 'Not answered: not the owner' },
  paired: { text: 'Paired' },
  failed: { text: 'Not sent', icon: CircleAlert, tone: 'failed' },
  unknown: { text: 'Not known whether it arrived', icon: CircleHelp, tone: 'unsure' },
}

const MADE_AT: Record<string, { where: string; link: string; how: string }> = {
  telegram: { where: '@BotFather', link: 'https://t.me/BotFather', how: 'In Telegram, write to @BotFather, send /newbot, and give it a name. It answers with the bot\'s token: paste that here.' },
  discord: { where: 'the Developer Portal', link: 'https://discord.com/developers/applications', how: 'In the Discord Developer Portal, make an application, open Bot, and copy its token (Reset Token shows it once). Then write to the bot in a direct message: Demido reads only direct messages, which needs no special permission.' },
}

function AddBot({ svc, onClose }: { svc: Service; onClose: () => void }) {
  const [token, setToken] = useState('')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const made = MADE_AT[svc.id]
  const add = async () => {
    setBusy(true); setProblem(null)
    try {
      const bot = await coreSend<CoreBot>('POST', '/bots', { service: svc.id, token: token.trim() })
      toast(`${bot.name} is connected. Pair it by sending it the code ${bot.code}.`, undefined, 'task-done')
      onClose()
    } catch (e) {
      setProblem((e as Error).message)
    }
    setBusy(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={`Add a ${svc.name} bot`} text={made.how}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !token.trim()} onClick={() => void add()}>{busy ? 'Asking ' + svc.name + '…' : 'Check and add'}</Button></>}>
      <div className="app-stack" style={{ marginBlockStart: 'var(--d-space-16)' }}>
        <label className="d-field"><span className="d-field__label">Bot token</span><input className="d-input d-input--mono" type="password" autoComplete="off" autoFocus value={token} onChange={(e) => setToken(e.target.value)} />
          <span className="d-field__help">Made at <a href={made.link} target="_blank" rel="noreferrer noopener">{made.where}</a>. Kept in the vault, never shown again. It is the bot's, not your account's.</span></label>
        {problem && <Signal level="caution">{problem}</Signal>}
      </div>
    </Dialog>
  )
}

function BotCard({ bot, svc }: { bot: CoreBot; svc: Service }) {
  const navigate = useNavigate()
  const away = useAway(bot)
  const { data: said = [], again: read } = useRead<Said[]>(`/bots/${encodeURIComponent(bot.id)}/messages`)
  const [removing, setRemoving] = useState(false)
  useEffect(() => onCoreEvent('bot.message', (e) => { if (e.subject === bot.id) void read() }), [bot.id])
  const remove = async () => {
    setRemoving(false)
    await coreSend('DELETE', `/bots/${encodeURIComponent(bot.id)}`).then(() => toast(`${bot.name} is no longer in Demido. Its session stays.`, undefined, 'task-done'), (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed'))
  }
  return (
    <article className="d-card">
      <header className="d-card__head">
        <Glyph name={away ? 'task-failed' : bot.owner ? 'task-done' : 'task-needs-input'} size="1.25rem" style={{ marginTop: '0.125rem' }} label={away ? 'Not connected' : bot.owner ? 'Paired and running' : 'Waiting to be paired'} />
        <div className="app-stack" style={{ gap: 'var(--d-space-2)', flex: 1 }}>
          <h3 className="d-card__title">{bot.name}</h3>
          <span className="d-card__sub">{[!away && 'connected', bot.owner && `answers only ${bot.owner_name ?? bot.owner}`, bot.token && `token …\u2060${bot.token.ends_with}`].filter(Boolean).join(' · ')}</span>
        </div>
        {bot.session_id && <Button size="sm" variant="ghost" onClick={() => navigate(`/sessions/${encodeURIComponent(bot.session_id!)}`)}><Icon icon={ExternalLink} size="sm" />Its session</Button>}
        <Button size="sm" variant="ghost" onClick={() => setRemoving(true)}><Icon icon={Trash2} size="sm" />Remove</Button>
      </header>
      <div className="d-card__body app-stack">
        <StandingLine of={bot} kind="bots" service={svc.name} card />
        {!bot.owner && bot.code && (
          <Signal level="note">To pair it, send it {svc.id === 'telegram' ? <>the message <span className="d-mono">/start {bot.code}</span></> : <>a direct message with <span className="d-mono">{bot.code}</span></>} from your own {svc.name} account. That account alone is answered from then on; anyone else who writes to it is told it answers only its owner, and nothing they write reaches a model.</Signal>
        )}
        {said.length > 0 ? (
          <ul className="d-list">
            {said.slice(-30).map((s, i) => (
              <li key={i} className="d-row d-row--compact">
                <span className="d-row__text">
                  <span className="d-row__title">{s.way === 'in' ? s.from : bot.name}<span className="d-type-caption d-text-tertiary"> · {new Date(s.at).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })}</span></span>
                  <span className="d-row__sub" style={{ whiteSpace: 'pre-wrap' }}>{s.text}</span>
                  {BECAME[s.state] && <span className="bot__became" data-tone={BECAME[s.state]!.tone}>{BECAME[s.state]!.icon && <Icon icon={BECAME[s.state]!.icon!} size="sm" />}{BECAME[s.state]!.text}</span>}
                </span>
              </li>
            ))}
          </ul>
        ) : <p className="d-type-caption d-text-secondary">Nothing has come to it yet.</p>}
      </div>
      {removing && <Dialog open onOpenChange={(o) => !o && setRemoving(false)} title={`Remove ${bot.name}?`} text={`Demido stops answering it and forgets its token and its messages. The bot itself stays at ${svc.name} until you delete it there; its session in Demido stays.`} actions={<><Button onClick={() => setRemoving(false)}>Cancel</Button><Button variant="danger" onClick={() => void remove()}>Remove</Button></>} />}
    </article>
  )
}

function BotsPage({ svc }: { svc: Service }) {
  const { data, error, again: read } = useRead<CoreBot[]>('/bots')
  const bots = data?.filter((x) => x.service === svc.id)
  const [adding, setAdding] = useState(false)
  useEffect(() => {
    const offs = ['bot.added', 'bot.removed', 'bot.paired', 'bot.stopped'].map((k) => onCoreEvent(k, () => void read()))
    return () => offs.forEach((off) => off())
  }, [])
  return (
    <Page title={svc.name} lead={svc.bot ? `Talk to Demido from ${svc.name}, through a bot of your own.` : 'Not open to programs: there is no allowed way in.'}
      about={svc.bot ? `A bot is ${svc.name}'s own, allowed way for a program. It is an account of its own: it cannot read your chats.` : 'WhatsApp has no bots for people, and no allowed way for a program to use a personal account.'}
      actions={svc.bot && bots && bots.length > 0 ? <Button variant="primary" onClick={() => setAdding(true)}><Icon icon={KeyRound} />Add a {svc.name} bot</Button> : undefined}>
      {error && <Signal level="caution">The core did not say. {error}</Signal>}
      {svc.bot && (
        <Section title="Bots" hint="What the owner writes goes into a session of its own, with a note of where it came from; the answer comes back as plain text, a message a second. A use of a tool that needs your yes is asked there in words: reply yes or no.">
          <div className="app-stack">
            {bots?.map((b) => <BotCard key={b.id} bot={b} svc={svc} />)}
            {bots && bots.length === 0 && <Empty icon={Bot} title={`No ${svc.name} bot yet`} text={`Make one in ${svc.name}, give Demido its token, and write to it.`} action={<Button variant="primary" onClick={() => setAdding(true)}><Icon icon={KeyRound} />Add a {svc.name} bot</Button>} />}
          </div>
        </Section>
      )}
      {adding && <AddBot svc={svc} onClose={() => { setAdding(false); void read() }} />}
    </Page>
  )
}

/** A tab's name, with a mark when one of those on it is not connected. */
function Tab({ of: all, svc, children }: { of: (LinkedAccount | CoreBot)[] | undefined; svc: Service; children: string }) {
  return <span className="msgs__tab">{children}<span className="msgs__tab-marks">{all?.filter((x) => x.service === svc.id).map((x) => <StandingMark key={x.id} of={x} />)}</span></span>
}

function Messenger({ svc }: { svc: Service }) {
  const [tab, setTab] = useState<'account' | 'bots'>('account')
  // How each stands is seen on its tab, also from the other one.
  const { data: linked } = useRead<LinkedAccount[]>('/linked')
  const { data: bots } = useRead<CoreBot[]>(svc.bot ? '/bots' : null)
  useStandings('/bots', 'bot')
  return (
    <div className="msgs">
      <header className="chat__head msgs__top">
        <span className="d-type-headline">{svc.name}</span>
        {svc.bot && <Segmented small label="Show" value={tab} onChange={setTab} options={[
          { value: 'account', label: <Tab of={linked} svc={svc}>Your account</Tab> },
          { value: 'bots', label: <Tab of={bots} svc={svc}>Bots</Tab> },
        ]} />}
      </header>
      {tab === 'bots' && svc.bot ? <BotsPage svc={svc} /> : <YourAccount svc={svc} />}
    </div>
  )
}

function OfService() {
  const { service } = useParams()
  const svc = SERVICES.find((s) => s.id === service)
  return svc ? <Messenger key={svc.id} svc={svc} /> : <Navigate to="/messages/whatsapp" replace />
}

function MessagesPage() {
  return (
    <Routes>
      <Route path=":service" element={<OfService />} />
      <Route path="*" element={<Navigate to="/messages/whatsapp" replace />} />
    </Routes>
  )
}

export const feature: Feature = {
  id: 'messages', title: 'Messages', icon: MessagesSquare, group: 'connect', order: 2, path: 'messages', Page: MessagesPage,
  // One feature, three places in the navigation: each service is browsed on its own.
  nav: SERVICES.map((s) => ({ title: s.name, icon: s.icon, path: `messages/${s.id}` })),
}
