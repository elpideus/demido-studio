/* What an account's mail server answers while the person is away (DECISIONS Y32). The server does it, so it goes on with this
   computer off; where it does not offer that, the window says who does it instead. */
import { useEffect, useId, useState } from 'react'
import { coreSend } from '@/data/core'
import { refresh, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Dialog, Signal, Skeleton, Toggle } from '@/ui'
import { DateField } from '@/ui/date'
import { fullDay } from '@/ui/format'
import type { Account } from './compose'
import { base } from './words'

interface AwayText { on: boolean; subject: string; text: string; from: string; until: string; before?: string | null }
interface AwayNow { offered: boolean; why: string | null; away: AwayText }

/** A day as the core keeps it, `2026-12-31`, from the start of that day here; and the other way round. */
const written = (at: number | null) => { if (at === null) return ''; const d = new Date(at); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}` }
const read = (day: string) => { const [y, m, d] = day.split('-').map(Number); return y && m && d ? new Date(y, m - 1, d).getTime() : null }

export function Away({ account, onClose }: { account: Account; onClose: () => void }) {
  const path = `${base(account.id)}/away`
  const { data, error, again } = useRead<AwayNow>(path)
  const [a, setA] = useState<AwayText | null>(null)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const id = useId()
  useEffect(() => { if (data && !a) setA(data.away) }, [data, a])
  const set = (patch: Partial<AwayText>) => setA((was) => was && { ...was, ...patch })
  const backwards = Boolean(a?.from && a.until && a.until < a.from), ready = a && (!a.on || (a.text.trim() && !backwards))
  const go = async () => {
    if (!a || !ready || busy) return
    setBusy(true); setProblem(null)
    try {
      await coreSend('PUT', path, a)
      refresh(path)
      toast(a.on ? `${account.address} answers while you are away${a.until ? `, up to ${fullDay(read(a.until)!)}` : ''}.` : `${account.address} answers nothing by itself now.`, undefined, 'task-done')
      onClose()
    } catch (e) { setProblem((e as Error).message); setBusy(false) }
  }
  const offered = data?.offered
  return (
    <Dialog open wide={offered} onOpenChange={(o) => !o && !busy && onClose()} title="Answer while I am away" text={offered ? `Whoever writes to ${account.address} gets this answer, each at most once a week. The mail server does it, also with this computer off.` : account.address}
      actions={offered ? <><Button disabled={busy} onClick={onClose}>Cancel</Button><Button variant="primary" disabled={busy || !ready} onClick={() => void go()}>{busy ? 'Telling the server…' : 'Keep'}</Button></> : <Button onClick={onClose}>Close</Button>}>
      {error && !data ? <Signal level="caution" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>The server could not be asked. {error}</Signal>
        : !data || !a ? <Skeleton rows={3} />
        : !offered ? <Signal level="note">{data.why ?? 'This mail server does not offer it.'}</Signal>
        : (
          <form className="mail__form" onSubmit={(e) => { e.preventDefault(); void go() }}>
            <Toggle label="Answer for me" checked={a.on} onChange={(on) => set({ on })} />
            <div className="mail__add-two">
              <div className="d-field"><label className="d-field__label" htmlFor={`${id}-from`}>From</label><DateField id={`${id}-from`} disabled={!a.on} at={read(a.from)} onChange={(at) => set({ from: written(at) })} /><span className="d-field__help">Empty: from now on.</span></div>
              <div className="d-field"><label className="d-field__label" htmlFor={`${id}-until`}>Last day</label><DateField id={`${id}-until`} disabled={!a.on} at={read(a.until)} onChange={(at) => set({ until: written(at) })} /><span className="d-field__help">{backwards ? 'That is before the first day.' : 'Empty: until you turn it off.'}</span></div>
            </div>
            <label className="d-field"><span className="d-field__label">Subject</span><input className="d-input" disabled={!a.on} placeholder="Empty: “Re:” and what they wrote about" value={a.subject} onChange={(e) => set({ subject: e.target.value })} /></label>
            <label className="d-field"><span className="d-field__label">Answer</span><textarea className="d-input" rows={6} disabled={!a.on} placeholder="I am away until Monday, and read my mail then." value={a.text} onChange={(e) => set({ text: e.target.value })} /></label>
            {problem && <Signal level="caution">{problem}</Signal>}
            <button type="submit" hidden />
          </form>
        )}
    </Dialog>
  )
}
