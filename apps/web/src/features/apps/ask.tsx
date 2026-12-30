/* A model asked for an app, or for a change to one, in the person's own words: in a session of its own, which opens. What
   Demido adds after their words says which app (`(This is about …)`: the core knows it for Demido's words, not theirs).
   The model asks them there before the app may use anything more, and the version before is kept. */
import { useState } from 'react'
import type { AppSummary } from '@/data/apps'
import { firstModel } from '@/data/model-choices'
import { changeSession, newSession, say } from '@/data/real-sessions'
import { openSession, rememberedChoice, useChoices } from '@/desktop/change-this'
import { Button, Dialog, Select, Signal } from '@/ui'
import { useNavigate } from 'react-router'

/** `begin`: words that are there at first, for the person to send or change. */
export function Asking({ app, begin = '', onClose }: { app?: AppSummary; begin?: string; onClose: () => void }) {
  const [words, setWords] = useState(begin)
  const [model, setModel] = useState(() => rememberedChoice().model ?? '')
  const [busy, setBusy] = useState(false)
  const choices = useChoices()
  const navigate = useNavigate()
  const send = async () => {
    const mine = words.trim()
    if (!mine || busy) return
    setBusy(true)
    const id = await newSession(model || firstModel())
    if (id) {
      await changeSession(id, { title: `${app ? `Change ${app.name}` : 'New app'}: ${mine.length > 50 ? `${mine.slice(0, 48)}…` : mine}` })
      const about = app ? `my app “${app.name}” in Demido. Read it with read_app first, then change it with change_app.` : 'a new app in Demido. Make it with make_app.'
      if (await say(id, `${mine}\n\n(This is about ${about})`)) { onClose(); void openSession(id); return }
    }
    setBusy(false)
  }
  return (
    <Dialog open wide onOpenChange={(o) => !o && onClose()} title={app ? `What should be different in ${app.name}?` : 'What should the app do?'}
      text={app ? 'A model changes it in a session of its own, where you can go on talking about it. The version before is kept.' : 'A model makes it in a session of its own, where you can go on talking about it. You are asked before it may use anything of yours.'}
      actions={<><Button onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !words.trim() || !choices.length} onClick={() => void send()}>{busy ? 'Asking…' : 'Ask a model'}</Button></>}>
      <textarea className="d-input" rows={4} dir="auto" aria-label={app ? 'What should be different' : 'What it should do'} value={words} onChange={(e) => setWords(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); void send() } }}
        placeholder={app ? 'Bigger buttons, and a way to start over' : 'Keeps a list of plants and says which to water today'} />
      {choices.length
        ? <label className="d-field"><span className="d-field__label">The model</span><Select label="The model" value={model} onChange={setModel} options={[{ value: '', label: 'The one new sessions start with' }, ...choices.map((c) => ({ value: c.id, label: c.label }))]} /></label>
        : <Signal level="note" actions={<Button size="sm" onClick={() => { onClose(); navigate('/models') }}>Models</Button>}>No model to ask: get one in Models, or in Providers choose one or add a server of your own.</Signal>}
    </Dialog>
  )
}
