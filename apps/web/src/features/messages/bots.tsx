/* A service's bots (DECISIONS G12 to G16; research note 32): the services' own allowed way in for a program. The person makes
   one, gives Demido its token, and pairs it by sending it a code; from then on what they write to it from the chat app goes
   into a session of its own, and the answer comes back there. Nobody else is answered. Every message the bot got and sent
   is shown here. */
import { useEffect, useState } from 'react'
import { useNavigate } from 'react-router'
import { Bot, CircleAlert, CircleHelp, ExternalLink, KeyRound, Trash2, type LucideIcon } from 'lucide-react'
import { coreSend, onCoreEvent } from '@/data/core'
import { useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Empty, Glyph, Icon, Signal, Skeleton } from '@/ui'
import { longTime } from '@/ui/format'
import type { Service } from './services'
import { StandingLine, useAway, type Standing } from './standing'
import { stamp } from './when'
import './link.css'

interface KeyFacts { ends_with: string; kept_in: 'keyring' | 'file' }
export interface CoreBot { id: string; service: string; name: string; code: string | null; owner: string | null; owner_name: string | null; session_id: string | null; token: KeyFacts | null; running: boolean; problem: string | null; connection: Standing | null; created_at: number }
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
        <div className="bot__who">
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
          <ul className="bot__said">
            {said.slice(-30).map((s, i) => (
              <li key={i} data-way={s.way}>
                <span className="bot__one">
                  <span className="bot__from"><strong dir="auto">{s.way === 'in' ? s.from : bot.name}</strong><time title={longTime(s.at)}>{stamp(s.at)}</time></span>
                  <span className="bot__text" dir="auto">{s.text}</span>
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

/** The service's bots: what they are for, each with how it stands and what was said to it. */
export function BotsPage({ svc, adding, onAdd }: { svc: Service; adding: boolean; onAdd: (on: boolean) => void }) {
  const { data, error, again: read } = useRead<CoreBot[]>('/bots')
  const bots = data?.filter((x) => x.service === svc.id)
  useEffect(() => {
    const offs = ['bot.added', 'bot.removed', 'bot.paired', 'bot.stopped'].map((k) => onCoreEvent(k, () => void read()))
    return () => offs.forEach((off) => off())
  }, [])
  return (
    <div className="app-page"><div className="app-page__inner app-page__inner--narrow">
      {error && <Signal level="caution" actions={<Button size="sm" onClick={() => void read()}>Try again</Button>}>Your bots were not read. {error}</Signal>}
      {bots && bots.length > 0 && <p className="bot__lead">Write to your bot in {svc.name}, and Demido answers there. Each has a session of its own. When a tool needs your yes, the bot asks for it: answer yes or no.</p>}
      {!bots && !error && <Skeleton rows={4} lead />}
      {bots?.map((b) => <BotCard key={b.id} bot={b} svc={svc} />)}
      {bots?.length === 0 && <Empty icon={Bot} title={`No ${svc.name} bot yet`} text={`A bot is an account of its own, made in ${svc.name}: write to it from your phone, and Demido answers there. It cannot read your chats.`} action={<Button variant="primary" onClick={() => onAdd(true)}><Icon icon={KeyRound} />Add a {svc.name} bot</Button>} />}
      {adding && <AddBot svc={svc} onClose={() => { onAdd(false); void read() }} />}
    </div></div>
  )
}
