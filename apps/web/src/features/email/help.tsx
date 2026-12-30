/* "Help me write" (DECISIONS Y16): one of the person's models writes the message from their words, or makes what is written
   better. Nothing is sent by it. */
import { useEffect, useRef, useState } from 'react'
import { Sparkles, X } from 'lucide-react'
import { coreSend } from '@/data/core'
import { toast } from '@/data/toasts'
import { useChoices, type Choice } from '@/desktop/change-this'
import { Button, Icon, Select, Signal, Tip } from '@/ui'
import { isSend } from '@/ui/keys'
import { QUOTED, SIGNED } from './words'
import type { Written } from './writing'

/** The model asked last, kept in this browser. */
const HELPER = 'demido.emailHelp'

/** What the person writes, and what follows it that is not to be rewritten: their signature, and the message answered or
    forwarded below (as `quote` and Forward put it). */
export function ownPart(text: string): [string, string] {
  const quoted = text.search(QUOTED), own = quoted < 0 ? text : text.slice(0, quoted), sign = own.lastIndexOf(SIGNED)
  const at = sign >= 0 ? sign : quoted
  return at < 0 ? [text, ''] : [text.slice(0, at), text.slice(at)]
}

/** The models that help with mail: on this computer, on a server of the person's own, or at a provider. Not Claude Code or
    OpenCode, which have no tools for mail. */
function useMailModel(): [Choice[], Choice | undefined, (id: string) => void] {
  const choices = useChoices().filter((m) => !m.id.startsWith('claude-code/') && !m.id.startsWith('opencode/'))
  const [model, setModel] = useState(() => { try { return localStorage.getItem(HELPER) ?? '' } catch { return '' } })
  const choose = (id: string) => {
    setModel(id)
    try { localStorage.setItem(HELPER, id) } catch { /* asked again next time */ }
  }
  return [choices, choices.find((m) => m.id === model) ?? choices[0], choose]
}

const EASY = ['Shorter', 'Friendlier', 'More formal', 'Fix the spelling']

export function Helper({ c, onWritten, onClose }: { c: Written; onWritten: (given: string, text: string, model: string) => void; onClose: () => void }) {
  const [choices, chosen, setModel] = useMailModel()
  const [ask, setAsk] = useState('')
  const [busy, setBusy] = useState(false)
  const some = Boolean(ownPart(c.text)[0].trim())
  // What is passed on is in the text already.
  const about = c.answers?.how === 'reply' ? c.answers : null
  // Closed while the model writes: its words are not wanted any more.
  const here = useRef(true)
  useEffect(() => { here.current = true; return () => { here.current = false } }, [])
  const help = async (how = ask) => {
    if (!chosen || busy) return
    setBusy(true)
    setModel(chosen.id)
    try {
      // Only what the person writes is given and rewritten; the message quoted or forwarded below stays as it is.
      const [own, below] = ownPart(c.text)
      const done = await coreSend<{ text: string; model: string }>('POST', `/email/accounts/${encodeURIComponent(c.account)}/help`, {
        model: chosen.id, ask: how, to: c.to, subject: c.subject, text: own,
        // Written from another account, it still answers a message of this one.
        of: about?.account ?? null, folder: about?.folder ?? null, uid: about?.uid ?? null, validity: about?.validity ?? null,
      })
      if (here.current) onWritten(c.text, `${done.text}${below}`, chosen.label)
    } catch (e) {
      if (here.current) toast(`Not written. ${(e as Error).message}`, undefined, 'task-failed')
    }
    if (here.current) setBusy(false)
  }
  if (choices.length === 0) return <div className="mail__help"><Signal level="note" actions={<Button size="sm" onClick={onClose}>Close</Button>}>No model to write with: get one in Models, or in Providers choose one or add a server of your own.</Signal></div>
  return (
    <div className="mail__help" role="group" aria-label="Help me write" data-busy={busy ? '' : undefined}>
      <div className="mail__help-ask">
        <Icon icon={Sparkles} size="sm" />
        <input className="mail__line" autoFocus aria-label="What it should say" placeholder={some ? 'What should change? Empty: clearer and well put' : 'What should it say? “Yes, but not before Friday”'} value={ask}
          onChange={(e) => setAsk(e.target.value)} onKeyDown={(e) => { if (isSend(e) && !e.ctrlKey && !e.metaKey) { e.preventDefault(); void help() } if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); e.stopPropagation(); onClose() } }} />
        <Button size="sm" variant="primary" disabled={busy} onClick={() => void help()}>{busy ? 'Writing…' : some ? 'Rewrite' : 'Write it'}</Button>
        <Tip label="Close"><Button size="sm" variant="ghost" iconOnly aria-label="Close the help" onClick={onClose}><Icon icon={X} size="sm" /></Button></Tip>
      </div>
      <div className="mail__help-how">
        {some && EASY.map((how) => <button key={how} type="button" className="d-chip" disabled={busy} onClick={() => void help(how)}>{how}</button>)}
        <span className="mail__gap" />
        <Select label="The model that writes" value={chosen?.id ?? ''} onChange={setModel} options={choices.map((m) => ({ value: m.id, label: m.label }))} />
      </div>
      <p className="d-type-caption d-text-tertiary">{about ? 'It reads the message you answer, as someone else’s words. ' : ''}Nothing is sent: you read it first.</p>
    </div>
  )
}
