/* One ask panel everywhere (IDEAS 66, DECISIONS I26): beside a chat, a mail, a file, a page in the browser and a chart,
   a small conversation about the thing in front of the person, answered there, without leaving it. It is a session of
   its own: the core makes it with the thing shown to its model as someone else's words (a mail and a chat read with
   their own tools), and "Open as a session" leads to all of it. Asking again about the same thing, while the window
   is open, goes on in the same session. */
import { useEffect, useRef, useState } from 'react'
import { back, draftOf, dropDraft, setDraft, useDraft } from '@/data/drafts'
import { ownWords } from '@/data/own-words'
import { useNavigate } from 'react-router'
import { MessageSquareText, SendHorizontal, Square, X } from 'lucide-react'
import { Button, cx, Glyph, Icon, Select, Signal, Tip } from '@/ui'
import { Prose } from '@/ui/prose'
import { useInDetails } from '@/ui/screen'
import { ASK_MODEL, askAbout, askedAbout, readsThings, useInFront, type Askable } from '@/data/about'
import { useFirstChosen } from '@/data/model-choices'
import { toast } from '@/data/toasts'
import { say, stopAnswer, useOpenSession, useReal, type CoreMessage } from '@/data/real-sessions'
import { useChoices } from '@/desktop/change-this'

/** The models that can answer here: those that use Demido's tools (Claude Code and OpenCode work with their own). The
    last one chosen is remembered. */
export function useAskModel(): [{ id: string; label: string }[], string | undefined, (id: string) => void] {
  const choices = useChoices().filter((m) => readsThings(m.id))
  const [model, setModel] = useState(() => { try { return localStorage.getItem(ASK_MODEL) ?? '' } catch { return '' } })
  const choose = (id: string) => {
    setModel(id)
    try { localStorage.setItem(ASK_MODEL, id) } catch { /* chosen again next time */ }
  }
  const usual = useFirstChosen()
  return [choices, (choices.find((m) => m.id === model) ?? choices.find((m) => m.id === usual) ?? choices[0])?.id, choose]
}

/** One answer. The words of one being written are read here, so that they draw nothing else again. */
function Answer({ m }: { m: CoreMessage }) {
  const arrived = useReal((s) => s.writing[m.id]?.text)
  const writing = m.state === 'answering'
  const text = writing ? (arrived ?? '') : m.content
  return (
    <div className="app-ask__line" data-who="demido">
      <Glyph name="model-loaded" busy={writing} tone="live" />
      {text ? <div className="app-ask__answer"><Prose text={text} writing={writing} /></div> : <p className="d-text-tertiary">{writing ? 'Reading…' : m.state === 'failed' ? 'It could not answer.' : ''}</p>}
    </div>
  )
}

/** A small conversation about a thing. In a screen's `details` it fills them, and has no head of its own: they have a name and
    a way to shut them. Anywhere else it is a column with its own, and `onClose` shuts it. */
export function AskBeside({ about, title, suggestions, onClose }: { about: Askable; title: string; suggestions: string[]; onClose?: () => void }) {
  const inDetails = useInDetails()
  const key = JSON.stringify(about)
  // Read by the thing in front each time it is drawn: what was asked about one is never shown beside another.
  const session = askedAbout(about)
  // What is typed about each thing is kept under that thing.
  const [q, setQ] = useDraft(`ask/${key}`, '')
  const [sendingFor, setSending] = useState<string | null>(null)
  const sending = sendingFor === key
  const box = useRef<HTMLDivElement>(null)
  const navigate = useNavigate()
  const [models, model, chooseModel] = useAskModel()
  const detail = useOpenSession(session)
  const messages = (detail?.messages ?? []).filter((m) => m.role !== 'session')
  const last = messages.at(-1)
  const busy = sending || !!detail?.answering
  const growing = useReal((s) => (last ? (s.writing[last.id]?.text.length ?? 0) : 0))
  useEffect(() => { if (box.current) box.current.scrollTop = box.current.scrollHeight }, [messages.length, growing])

  const ask = async (text: string) => {
    const mine = text.trim()
    if (!mine || busy || (!session && !model)) return
    // A suggestion pressed leaves what is typed where it is.
    const typed = draftOf(`ask/${key}`, '').trim() === mine
    if (typed) dropDraft(`ask/${key}`)
    const putBack = () => { if (typed) setDraft(`ask/${key}`, '', (since) => back(mine, since)) }
    setSending(key)
    try {
      if (session) {
        if (!(await say(session, mine))) putBack()
      } else {
        await askAbout(about, mine, model)
      }
    } catch (e) {
      putBack()
      toast(`Not asked. ${(e as Error).message}`, undefined, 'task-failed')
    } finally {
      setSending((of) => (of === key ? null : of))
    }
  }

  const Part = inDetails ? 'section' : 'aside'
  return (
    <Part className={cx('app-ask', inDetails ? 'app-ask--in scr__fill' : 'app-ask--beside')} aria-label={title}>
      {(!inDetails || session) && (
        <header className="app-ask__head">
          {!inDetails && <><Icon icon={MessageSquareText} size="sm" /><span className="app-ask__title">{title}</span></>}
          {session && <Tip label="Open as a session, with everything it did" side="bottom"><Button size="sm" variant="ghost" onClick={() => navigate(`/sessions/${encodeURIComponent(session)}`)}>Open</Button></Tip>}
          {!inDetails && onClose && <Tip label="Close" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} size="sm" /></Button></Tip>}
        </header>
      )}
      <div className="app-ask__thread" ref={box}>
        {messages.length === 0 && !sending && (models.length === 0 ? (
          <Signal level="note">No model to ask: get one in Models, or in Providers choose one or add a server of your own. Claude Code and OpenCode work with their own tools, not these.</Signal>
        ) : (
          <div className="app-stack">
            <p className="d-text-secondary">Ask about it here: the model answers beside it, in a session of its own.</p>
            <Select label="The model that answers" value={model ?? ''} onChange={chooseModel} options={models.map((m) => ({ value: m.id, label: m.label }))} />
            {suggestions.map((s) => <Button key={s} size="sm" onClick={() => void ask(s)}>{s}</Button>)}
          </div>
        ))}
        {messages.map((m) => {
          if (m.role === 'user') return <div key={m.id} className="app-ask__line" data-who="me"><p>{ownWords(m.content)}</p></div>
          return <Answer key={m.id} m={m} />
        })}
        {sending && !session && <div className="app-ask__line" data-who="demido"><Glyph name="model-loaded" busy tone="live" /><p className="d-text-tertiary">Showing it to the model…</p></div>}
        {detail?.asking && (
          <Signal level="caution" actions={<Button size="sm" onClick={() => session && navigate(`/sessions/${encodeURIComponent(session)}`)}>Open</Button>}>
            It waits for your yes to {detail.asking.tool.replaceAll('_', ' ')}: answer it in the session.
          </Signal>
        )}
      </div>
      <form className="app-ask__box" onSubmit={(e) => { e.preventDefault(); void ask(q) }}>
        <input className="d-input" aria-label={`Ask about ${title}`} placeholder="Ask about it" value={q} onChange={(e) => setQ(e.target.value)} />
        {busy && session
          ? <Button iconOnly aria-label="Stop" type="button" onClick={() => void stopAnswer(session)}><Icon icon={Square} /></Button>
          : <Button variant="primary" iconOnly aria-label="Ask" type="submit" disabled={!q.trim() || busy}><Icon icon={SendHorizontal} /></Button>}
      </form>
    </Part>
  )
}
