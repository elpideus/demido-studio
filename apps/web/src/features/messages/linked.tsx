/* One chat app: WhatsApp, Telegram or Discord. The person's own accounts of it (DECISIONS G17 to G21, G26), each with its
   chats (conversation.tsx); where there is none yet, or another one is wanted, the steps to link it (link.tsx); and the
   service's bots (bots.tsx). Which of these is shown is chosen at the left. */
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowLeft, Bot, KeyRound, Link2, Trash2 } from 'lucide-react'
import { coreSend, onCoreEvent } from '@/data/core'
import { draftOf, dropDraft, setDraft, useDraft } from '@/data/drafts'
import { useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Icon, Signal, Skeleton } from '@/ui'
import { List, Place } from '@/ui/list'
import { Main, Screen, Side } from '@/ui/screen'
import { useAsked } from '@/ui/searched'
import { BotsPage, type CoreBot } from './bots'
import { Chats, type AppPage, type Told } from './conversation'
import { LinkSteps } from './link'
import { forgetAccount, moveTo } from './outbox'
import type { Service } from './services'
import { StandingMark, useStandings, type Standing } from './standing'
import { WordsAccount } from './words'

export interface Step { kind: 'code' | 'password' | 'qr' | 'pair_code'; hint: string | null; show: string | null; problem: string | null }
export interface LinkedAccount { id: string; service: string; name: string; handle: string; /** Its own id at the service. */ me?: string; state: 'linking' | 'linked' | 'gone'; step: Step | null; running: boolean; problem: string | null; connection: Standing | null; send_read: boolean; created_at: number }

const base = (id: string) => `/linked/${encodeURIComponent(id)}`

/** An account whose link its service ended, being linked again: kept until it is, so that what was typed to its chats and
    what did not go are its own again. */
interface Relinking { id: string; handle: string; /** Those there were beside it: one more is what was linked. */ beside: string[] }
const NOT_RELINKING: Relinking | null = null

export function ChatApp({ svc }: { svc: Service }) {
  const { data, error, again } = useRead<LinkedAccount[]>('/linked')
  useStandings('/linked', 'linked')
  // How each bot stands is seen on their place, also from the chats.
  const { data: allBots } = useRead<CoreBot[]>(svc.bot ? '/bots' : null)
  useStandings('/bots', 'bot')
  const bots = allBots?.filter((b) => b.service === svc.id)
  const accounts = data?.filter((x) => x.service === svc.id)
  const [page, setPage] = useState<AppPage['name'] | null>(null)
  const [adding, setAdding] = useState(false)
  const [removing, setRemoving] = useState<LinkedAccount | null>(null)
  const [ending, setEnding] = useState<LinkedAccount | null>(null)
  const [relinking, setRelinking] = useDraft<Relinking | null>(`relink/${svc.id}`, NOT_RELINKING)
  const [elsewhere, setElsewhere] = useState(false)
  const remembered = `demido.account.${svc.id}`
  const [chosen, setChosen] = useState(() => { try { return localStorage.getItem(remembered) } catch { return null } })
  const choose = (id: string) => {
    setChosen(id)
    try { localStorage.setItem(remembered, id) } catch { /* the first is shown next time */ }
  }
  // What the address asks for: `?account=&chat=&message=`, or `?account=&q=<words>`.
  const asked = useAsked(['account', 'chat', 'message', 'q'])
  const [told, setTold] = useState<Told | null>(null)
  const done = useCallback(() => setTold(null), [])
  useEffect(() => {
    const chat = asked?.get('chat') ?? null, q = asked?.get('q') ?? null
    if (!asked || (!chat && !q)) return
    let wanted = true
    // What is known of the accounts may be of an hour ago: whether this one is there is said by the core.
    void again().then(() => {
      if (!wanted) return
      setTold({ account: asked.get('account'), chat, message: asked.get('message'), said: (asked.state as { said?: number } | null)?.said, q })
      setPage(null)
    })
    return () => { wanted = false }
  }, [asked])
  useEffect(() => {
    if (!told?.account || !accounts) return
    if (accounts.some((a) => a.id === told.account && a.state !== 'linking')) choose(told.account)
    else { setTold(null); toast(told.chat ? 'That chat is of an account that is no longer in Demido.' : 'That account is no longer in Demido.') }
  }, [told, Boolean(accounts)])
  useEffect(() => {
    const offs = ['linked.added', 'linked.changed', 'linked.linked', 'linked.removed', 'linked.gone', 'linked.stopped'].map((k) => onCoreEvent(k, () => void again()))
    // The phone linked an account that is here: said, as nothing else shows it.
    offs.push(onCoreEvent('linked.twice', (e) => {
      const { service, said } = e.data
      if (service === svc.id && typeof said === 'string') toast(said, undefined, 'task-failed')
    }))
    return () => offs.forEach((o) => o())
  }, [])
  // The same account is back, under another id: what was its own moves there.
  const back = relinking ? accounts?.find((a) => a.state === 'linked' && a.id !== relinking.id && a.handle === relinking.handle) : undefined
  useEffect(() => {
    if (!back) return
    const was = draftOf<Relinking | null>(`relink/${svc.id}`, NOT_RELINKING)
    if (!was) return
    moveTo(was.id, back.id)
    dropDraft(`relink/${svc.id}`)
    choose(back.id)
    toast(`${back.name} is linked again.`, undefined, 'task-done')
  }, [back?.id])
  // Another one was linked beside those there were: its chats are shown.
  const before = useRef<string[] | null>(null)
  const more = page === 'link' && before.current ? accounts?.find((a) => a.state === 'linked' && !before.current!.includes(a.id)) : undefined
  useEffect(() => {
    if (!more) return
    before.current = null
    choose(more.id)
    setPage(null)
    toast(`${more.name} is linked.`, undefined, 'task-done')
  }, [more?.id])
  const remove = async (a: LinkedAccount) => {
    setRemoving(null)
    await coreSend('DELETE', base(a.id)).then(() => { forgetAccount(a.id); if (a.state !== 'linking') toast(`${a.name} is no longer in Demido.`, undefined, 'task-done') }, (e: Error) => toast(`Not removed. ${e.message}`, undefined, 'task-failed'))
    void again()
  }
  const linkAgain = async (a: LinkedAccount) => {
    setEnding(null)
    setPage(null)
    setDraft<Relinking | null>(`relink/${svc.id}`, NOT_RELINKING, { id: a.id, handle: a.handle, beside: (accounts ?? []).filter((x) => x.id !== a.id && x.state !== 'linking').map((x) => x.id) })
    setElsewhere(false)
    await coreSend('DELETE', base(a.id)).catch((e: Error) => { setRelinking(null); toast(`Not begun. ${e.message}`, undefined, 'task-failed') })
    void again()
  }
  const linkMore = () => {
    before.current = (accounts ?? []).filter((a) => a.state === 'linked').map((a) => a.id)
    setPage('link')
  }

  const marks = bots?.map((b) => <StandingMark key={b.id} of={b} />)
  const botsPage = (
    <BotsPage svc={svc} adding={adding} onAdd={setAdding} />
  )
  const addBot = bots && bots.length > 0 ? <Button size="sm" variant="primary" onClick={() => setAdding(true)}><Icon icon={KeyRound} size="sm" />Add a bot</Button> : undefined
  /** The screen before there is an account: its places, where there is more than one, and one page. */
  const bare = (title: string, content: ReactNode, actions?: ReactNode) => (
    <Screen name={svc.id} place={page ?? ''} list={svc.bot}>
      {svc.bot && (
        <Side icon={svc.icon} title={svc.name}>
          <List label={`${svc.name} places`}>
            <Place icon={Link2} name="Your account" current={page !== 'bots'} onSelect={() => setPage(null)} />
            <Place icon={Bot} name="Bots" current={page === 'bots'} onSelect={() => setPage('bots')} end={marks} />
          </List>
        </Side>
      )}
      {page === 'bots' && svc.bot ? <Main title="Bots" actions={addBot}>{botsPage}</Main> : <Main app={svc.bot ? undefined : { icon: svc.icon, title: svc.name }} title={title} actions={actions}>{content}</Main>}
    </Screen>
  )
  // Not read is not "none linked": the way to link one is shown only when the core says so.
  if (!accounts) return bare('Your account', <div className="app-page"><div className="app-page__inner app-page__inner--narrow">{error ? <Signal level="caution" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>Your account was not read. {error}</Signal> : <Skeleton rows={6} lead />}</div></div>)
  const all = accounts.filter((a) => a.state !== 'linking')
  const linking = relinking && !back && !elsewhere && all.every((a) => relinking.beside.includes(a.id))
  const linked = linking ? undefined : all.find((a) => a.id === chosen) ?? all[0]
  const pending = accounts.find((a) => a.state === 'linking') ?? null
  const steps = (
    <div className="app-page"><div className={`app-page__inner lk__page${svc.id === 'whatsapp' ? '' : ' app-page__inner--narrow'}`}>
      {!linked && all.length > 0 && <div><Button size="sm" variant="ghost" onClick={() => setElsewhere(true)}><Icon icon={ArrowLeft} size="sm" />Back to your other {svc.name} {all.length > 1 ? 'accounts' : 'account'}</Button></div>}
      <LinkSteps svc={svc} pending={pending} onDone={() => void again()} />
      {pending && <div><Button size="sm" variant="ghost" onClick={() => void remove(pending)}><Icon icon={Trash2} size="sm" />Start over</Button></div>}
    </div></div>
  )
  const beside: AppPage | null = page === 'bots' && svc.bot ? { name: 'bots', title: 'Bots', actions: addBot, content: botsPage }
    : page === 'link' ? { name: 'link', title: 'Link another account', actions: <Button size="sm" variant="ghost" onClick={() => { if (pending) void remove(pending); setPage(null) }}>Cancel</Button>, content: steps } : null
  return (
    <>
      {linked ? (
        <WordsAccount.Provider value={linked.id}>
          <Chats key={linked.id} account={linked} accounts={all} svc={svc} told={told} onTold={done} page={beside} onPage={setPage} bots={marks} onRemove={() => setRemoving(linked)} onAccount={choose} onLinkAgain={() => setEnding(linked)} onLinkMore={linkMore} />
        </WordsAccount.Provider>
      ) : bare(relinking ? 'Link your account again' : 'Link your account', steps)}
      {removing && <Dialog open onOpenChange={(o) => !o && setRemoving(null)} title={`Remove ${removing.name} from Demido?`} text={svc.id === 'discord' ? 'Demido forgets its token and what it kept. Change your Discord password to end the token.' : `Demido signs out at ${svc.name} and forgets what it kept. Nothing is deleted at ${svc.name}.`}
        actions={<><Button onClick={() => setRemoving(null)}>Cancel</Button><Button variant="danger" onClick={() => void remove(removing)}>Remove</Button></>} />}
      {ending && <Dialog open onOpenChange={(o) => !o && setEnding(null)} title={`Link ${ending.name} again?`} text={`Demido lets go of the old link and of the messages it kept, and ${svc.name} gives your chats again once it is linked. Nothing is deleted at ${svc.name}, and what you wrote and did not send stays.`}
        actions={<><Button onClick={() => setEnding(null)}>Cancel</Button><Button variant="primary" onClick={() => void linkAgain(ending)}>Link again</Button></>} />}
    </>
  )
}
