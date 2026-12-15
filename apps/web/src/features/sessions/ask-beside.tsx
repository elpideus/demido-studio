/* One ask panel everywhere (IDEAS 66, DECISIONS I26): beside a chat, a mail, a file, a page in the browser and a chart,
   a small conversation about the thing in front of the person, answered there, without leaving it. It is a session of
   its own: the core makes it with the thing shown to its model as someone else's words (a mail and a chat read with
   their own tools), and "Open as a session" leads to all of it. Asking again about the same thing, while the window
   is open, goes on in the same session. */
import { useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router'
import { MessageSquareText, SendHorizontal, Square, X } from 'lucide-react'
import { Button, Glyph, Icon, Select, Signal, Tip } from '@/ui'
import { Prose } from '@/ui/prose'
import { coreSend } from '@/data/core'
import { toast } from '@/data/store'
import { readSession, say, stopAnswer, useReal } from '@/data/real-sessions'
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

/** The models that can answer here: those that use Demido's tools (Claude Code and OpenCode work with their own). The
    last one chosen is remembered. */
function useAskModel(): [{ id: string; label: string }[], string | undefined, (id: string) => void] {
  const choices = useChoices().filter((m) => !m.id.startsWith('claude-code/') && !m.id.startsWith('opencode/'))
  const [model, setModel] = useState(() => { try { return localStorage.getItem(CHOSEN) ?? '' } catch { return '' } })
  const choose = (id: string) => {
    setModel(id)
    try { localStorage.setItem(CHOSEN, id) } catch { /* chosen again next time */ }
  }
  return [choices, (choices.find((m) => m.id === model) ?? choices[0])?.id, choose]
}

/** The person's own words: what the core added to say how to read the thing is not theirs to see again. */
const ownWords = (content: string) => content.replace(/\n\n\(This is about [\s\S]*\)\s*$/, '')

export function AskBeside({ about, title, suggestions, onClose }: { about: About; title: string; suggestions: string[]; onClose: () => void }) {
  const key = JSON.stringify(about)
  const [session, setSession] = useState<string | null>(() => asked.get(key) ?? null)
  const [q, setQ] = useState('')
  const [sending, setSending] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  const navigate = useNavigate()
  const [models, model, chooseModel] = useAskModel()
  useEffect(() => { setSession(asked.get(key) ?? null); setQ('') }, [key])
  useEffect(() => { if (session) void readSession(session) }, [session])
  const detail = useReal((s) => (session ? s.open[session] : undefined))
  const writing = useReal((s) => s.writing)
  const messages = (detail?.messages ?? []).filter((m) => m.role !== 'session')
  const last = messages.at(-1)
  const busy = sending || !!detail?.answering
  const growing = last ? (writing[last.id]?.text.length ?? 0) : 0
  useEffect(() => { if (box.current) box.current.scrollTop = box.current.scrollHeight }, [messages.length, growing])

  const ask = async (text: string) => {
    const mine = text.trim()
    if (!mine || busy || (!session && !model)) return
    setQ('')
    setSending(true)
    try {
      if (session) {
        if (!(await say(session, mine))) setQ(mine)
      } else {
        const made = await coreSend<{ id: string }>('POST', '/ask', { about, question: mine, model })
        asked.set(key, made.id)
        setSession(made.id)
        await readSession(made.id)
      }
    } catch (e) {
      setQ(mine)
      toast(`Not asked. ${(e as Error).message}`, undefined, 'task-failed')
    } finally {
      setSending(false)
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
          const text = m.state === 'answering' ? (writing[m.id]?.text ?? '') : m.content
          return (
            <div key={m.id} className="app-ask__line" data-who="demido">
              <Glyph name="model-loaded" busy={m.state === 'answering'} tone="live" />
              {text ? <div className="app-ask__answer"><Prose text={text} writing={m.state === 'answering'} /></div> : <p className="d-text-tertiary">{m.state === 'answering' ? 'Reading…' : m.state === 'failed' ? 'It could not answer.' : ''}</p>}
            </div>
          )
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
