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
import { Button, Glyph, Icon, Select, Signal, Tip } from '@/ui'
import { Prose } from '@/ui/prose'
import { coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { readSession, say, stopAnswer, useOpenSession, useReal, type CoreMessage } from '@/data/real-sessions'
import { useChoices } from '@/desktop/change-this'

export type About =
  | { kind: 'chat'; named: string; title: string }
  | { kind: 'mail'; account: string; folder?: string; uid: number }
  | { kind: 'file'; place: string; path: string }
  | { kind: 'page'; owner: string }
  | { kind: 'chart'; symbol: string; interval: number }

/** The session each thing was asked about in, while the window is open. */
const asked = new Map<string, string>()
const CHOSEN = 'demido.askModel'

/** Asks about a thing in a session of its own, and gives its id. Its panel goes on in the same one. */
export async function askAbout(about: About, question: string, model: string | undefined): Promise<string> {
  const made = await coreSend<{ id: string }>('POST', '/ask', { about, question, model })
  asked.set(JSON.stringify(about), made.id)
  await readSession(made.id)
  return made.id
}

/** The models that can answer here: those that use Demido's tools (Claude Code and OpenCode work with their own). The
    last one chosen is remembered. */
export function useAskModel(): [{ id: string; label: string }[], string | undefined, (id: string) => void] {
  const choices = useChoices().filter((m) => !m.id.startsWith('claude-code/') && !m.id.startsWith('opencode/'))
  const [model, setModel] = useState(() => { try { return localStorage.getItem(CHOSEN) ?? '' } catch { return '' } })
  const choose = (id: string) => {
    setModel(id)
    try { localStorage.setItem(CHOSEN, id) } catch { /* chosen again next time */ }
  }
  return [choices, (choices.find((m) => m.id === model) ?? choices[0])?.id, choose]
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

export function AskBeside({ about, title, suggestions, onClose }: { about: About; title: string; suggestions: string[]; onClose: () => void }) {
  const key = JSON.stringify(about)
  // Read by the thing in front each time it is drawn: what was asked about one is never shown beside another.
  const session = asked.get(key) ?? null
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

  return (
    <aside className="app-ask app-ask--beside" aria-label={title}>
      <header className="app-ask__head">
        <Icon icon={MessageSquareText} size="sm" />
        <span className="app-ask__title">{title}</span>
        {session && <Tip label="Open as a session, with everything it did" side="bottom"><Button size="sm" variant="ghost" onClick={() => navigate(`/sessions/${encodeURIComponent(session)}`)}>Open</Button></Tip>}
        <Tip label="Close" side="bottom"><Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} size="sm" /></Button></Tip>
      </header>
      <div className="app-ask__thread" ref={box}>
        {messages.length === 0 && !sending && (models.length === 0 ? (
          <Signal level="note">No model to ask: download one in Models, or choose one in Providers. Claude Code and OpenCode work with their own tools, not these.</Signal>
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
    </aside>
  )
}
