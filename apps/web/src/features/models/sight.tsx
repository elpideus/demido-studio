/* Whether a model sees (DECISIONS L37): for one that does, how it did at describing six drawn pictures; for one that cannot,
   the vision part made for the model it came from, offered once with its size, lent and tried; and who describes a picture
   for it meanwhile. */
import { useCallback, useEffect, useState } from 'react'
import { Eye, ScanEye } from 'lucide-react'
import { useDownloads } from '@/data/hub'
import type { LocalModel } from '@/data/local-models'
import { declineSight, lendSight, readSeers, readSight, takeSightAway, trySight, useSight, type Seers, type SightState } from '@/data/sight'
import { Button, Dialog, Glyph, Section, SettingRow, Signal, Skeleton } from '@/ui'
import { shortSize } from '@/ui/format'
import { Bar } from './parts'
import { day } from './words'

/** The pictures of the sight trial, by the name the core gives each. */
const PICTURES: Record<string, string> = { receipt: 'a receipt', bars: 'a bar chart', error: 'an error message', sign: 'a street sign', table: 'a table', code: 'some code' }
const shortRepo = (repo: string) => repo.split('/').pop() ?? repo

export interface Sight { st: SightState | null; seers: Seers | null; error: string | null; asking: boolean; look: (fresh?: boolean) => void }
/** What the core knows of a model's sight, read when its page is open and again when the core says it changed. */
export function useSightOf(id: string | null): Sight {
  const changed = useSight((s) => s.changed)
  const [at, setAt] = useState<{ id: string; st: SightState | null; error: string | null } | null>(null)
  const [seers, setSeers] = useState<{ id: string; seers: Seers } | null>(null)
  const [asking, setAsking] = useState(false)
  const read = useCallback((of: string, fresh: boolean, alive: () => boolean) => readSight(of, fresh).then((st) => { if (alive()) setAt({ id: of, st, error: null }) }, (e: Error) => { if (alive()) setAt((was) => ({ id: of, st: was?.id === of ? was.st : null, error: e.message })) }), [])
  useEffect(() => {
    if (!id) return
    let here = true
    void read(id, false, () => here)
    return () => { here = false }
  }, [id, changed, read])
  const st = at && at.id === id ? at.st : null
  const blind = Boolean(st && !st.sees)
  useEffect(() => {
    if (!id || !blind) return
    let here = true
    readSeers(id).then((s) => { if (here) setSeers({ id, seers: s }) }, () => {})
    return () => { here = false }
  }, [id, blind, st])
  return {
    st, seers: seers && seers.id === id ? seers.seers : null, error: at && at.id === id ? at.error : null, asking,
    look: (fresh = true) => { if (!id) return; setAsking(fresh); void read(id, fresh, () => true).finally(() => setAsking(false)) },
  }
}

export function SightPart({ m, sight, canLoad }: { m: LocalModel; sight: Sight; canLoad: boolean }) {
  const lending = useSight((s) => s.lending[m.id])
  const trying = useSight((s) => Boolean(s.trying[m.id]))
  const downloads = useDownloads((s) => s.list)
  const [sure, setSure] = useState(false)
  const { st, seers, error, asking, look } = sight
  if (!st) return (
    <Section title="Pictures">
      {error ? <Signal level="caution" actions={<Button size="sm" onClick={() => look(false)}>Try again</Button>}>Whether it sees could not be read. {error}</Signal> : <div className="d-settings"><Skeleton rows={1} lead /></div>}
    </Section>
  )
  const l = lending ?? st.lending
  const going = l && (l.state === 'downloading' || l.state === 'trying') ? l : null
  const score = st.sight ?? m.sight ?? null
  const download = l?.download ? downloads.find((d) => d.id === l.download) : undefined
  const part = st.found?.part

  if (st.sees) return (
    <Section title="Pictures">
      <div className="d-settings">
        <SettingRow icon={Eye} label={score ? `Described ${score[0]} of ${score[1]} test pictures rightly` : trying ? 'Being tried now' : 'It sees, and is not tried yet'}
          desc={st.lent ? <>With the vision part of {shortRepo(st.lent.base)}, which Demido lent it{st.lent.lent_at ? ` on ${day(st.lent.lent_at)}` : ''}.</> : 'It came with a vision part, so it reads the pictures given to it.'}
          details={<>
            <p>Demido has it describe {Object.values(PICTURES).join(', ')}, and checks each description for the facts in it: a few seconds. The best at it describes pictures for models that cannot see.</p>
            {l?.state === 'done' && l.trial && <p>Right the last time: {l.trial.seen.map((x) => PICTURES[x] ?? x).join(', ') || 'none'}.</p>}
            <p>Its vision part: {st.vision_part ?? 'in its own file'}{st.lent ? `, from ${st.lent.repo}` : ''}.</p>
          </>}>
          {st.lent && <Button size="sm" variant="ghost" disabled={trying} onClick={() => setSure(true)}>Take it away…</Button>}
          <Button size="sm" disabled={!canLoad || trying} onClick={() => void trySight(m.id)}>{trying ? 'Trying…' : score ? 'Try again' : 'Try it'}</Button>
        </SettingRow>
      </div>
      {sure && (
        <Dialog open onOpenChange={(o) => !o && setSure(false)} title="Take its vision part away?"
          text={<>The file{st.lent ? ` (${shortSize(st.lent.size)})` : ''} is deleted{m.state === 'loaded' ? ', after the model is unloaded' : ''}, and {m.id} cannot see again. A picture given to it is then described by a model that sees.</>}
          actions={<><Button onClick={() => setSure(false)}>Keep it</Button><Button variant="danger" onClick={() => { setSure(false); void takeSightAway(m.id) }}>Take it away</Button></>} />
      )}
    </Section>
  )

  const describer = seers?.chosen ?? seers?.seers[0]?.id ?? null
  const from = st.found?.base ? <>It was made from {st.found.base}{st.found.base_by ? ` (${st.found.base_by})` : ''}.</> : <>Neither its file nor Hugging Face names a model it was made from.</>
  return (
    <Section title="Pictures">
      <div className="d-settings">
        <SettingRow icon={Eye} label="It does not see"
          desc={describer ? <>{describer} looks at a picture for it{seers?.chosen ? ', as you chose in Settings' : ''}, and it is given the words.</> : seers ? 'No model here sees, so it is only told that a picture is there. A session offers to download one that does.' : 'It was published without a vision part.'}
          details={<><p>It was published without a vision part. {from}</p>{st.found?.base && !part && <p>No vision part made for that model was found on Hugging Face.</p>}</>}>
          {!going && <Button size="sm" variant="ghost" disabled={asking} onClick={() => look(true)}>{asking ? 'Asking…' : 'Look again'}</Button>}
        </SettingRow>
        {going && (
          <SettingRow icon={ScanEye} label={going.state === 'trying' ? 'Trying its new vision part' : 'Downloading a vision part'}
            desc={going.state === 'trying' ? 'On six drawn pictures. If it does not see with it, the part is taken away again.' : download?.total ? `${shortSize(download.done)} of ${shortSize(download.total)}` : 'It is among the downloads.'}>
            <Glyph name="task-running" busy label="Going on" />
          </SettingRow>
        )}
        {going?.state === 'downloading' && download && download.total > 0 && <div className="mdl-under"><Bar part={(download.done / download.total) * 100} label="Vision part" /></div>}
        {!going && st.offer && part && (
          <SettingRow icon={ScanEye} label={`It can see with a part made for ${shortRepo(part.base)}`} desc="Demido downloads it, gives it to this model and tries it on six drawn pictures."
            details={<p>{part.file.path}, from {part.repo}. {shortRepo(part.base)} is the model this one was made from. If it does not see with it, the part is taken away again.</p>}>
            <Button size="sm" variant="ghost" onClick={() => void declineSight(m.id)}>Not now</Button>
            <Button size="sm" variant="primary" onClick={() => void lendSight(m.id)}>Get it · {shortSize(part.file.size)}</Button>
          </SettingRow>
        )}
        {!going && st.found?.declined && part && !st.found.failed && (
          <SettingRow icon={ScanEye} label={`A part made for ${shortRepo(part.base)}`} desc="You said no to it, so it is not offered again.">
            <Button size="sm" onClick={() => void lendSight(m.id)}>Get it after all · {shortSize(part.file.size)}</Button>
          </SettingRow>
        )}
      </div>
      {!going && l?.state === 'failed' && <Signal level="caution">{l.problem}</Signal>}
      {!going && !l && st.found?.failed && <Signal level="caution">It was given a vision part before: {st.found.failed}</Signal>}
    </Section>
  )
}
