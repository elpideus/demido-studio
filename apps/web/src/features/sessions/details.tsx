/* More about a session, at the right of it: the model and what it takes, how full the conversation is, when it asks, its
   files, what it read outside. Everything here can be changed where it stands. */
import { useEffect, useMemo } from 'react'
import { ChevronsUpDown, FilePen, FileText, FolderOpen, FolderPlus, Globe, ScrollText, TriangleAlert } from 'lucide-react'
import { openArtifact } from '@/data/artifacts'
import { useCard } from '@/data/card'
import { useLocal } from '@/data/local-models'
import { openOutside } from '@/data/outside'
import { makeShorter, useReal, type CoreMessage, type SessionDetail } from '@/data/real-sessions'
import { watchFolders } from '@/data/session-files'
import { useArtifacts } from '@/features/files/artifact'
import { SessionSetField } from '@/features/models/sets'
import { SessionTools } from '@/features/tools/session-tools'
import { Button, Glyph, Icon, Menu, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { count, longTime, memory, plural, shortSize, shortTime } from '@/ui/format'
import { Fact, FactList, Fold, List, Row } from '@/ui/list'
import { useControls } from './controls'
import { shotsOf, type Shot } from './panels'
import { shownPath } from './said'

const STATE = { loaded: 'Loaded', loading: 'Loading', unloaded: 'Not loaded' }

/** A value with a menu to change it, as wide as the details. */
function Pick({ lead, label, end, items, name }: { lead?: React.ReactNode; label: string; end?: string; items: MenuEntry[]; name: string }) {
  return (
    <Menu align="end" items={items} trigger={
      <button type="button" className="sess-pick" aria-label={`${name}: ${label}${end ? `, ${end}` : ''}`} title={label}>
        {lead}<span className="sess-pick__name">{label}</span>{end && <span className="sess-pick__end">{end}</span>}<Icon icon={ChevronsUpDown} size="sm" />
      </button>
    } />
  )
}

/** Every page of the web the session's model read or opened, the last first, each once. */
function outside(messages: CoreMessage[]): { address: string; title: string }[] {
  const seen = new Map<string, string>()
  for (const s of messages.flatMap((m) => m.steps ?? [])) {
    if (s.state !== 'done') continue
    const address = s.page?.address ?? (['read_page', 'open_page', 'WebFetch', 'webfetch'].includes(s.tool) && typeof s.args?.url === 'string' ? s.args.url : null)
    if (!address || !/^https?:/.test(address)) continue
    const title = s.page?.title || seen.get(address) || ''
    seen.delete(address); seen.set(address, title)
  }
  return [...seen].reverse().map(([address, title]) => ({ address, title }))
}
/** Where a folder is, by the two it is in: the end of a path tells more than its beginning. */
const within = (folder: string) => { const parts = folder.split(/[\\/]/).filter(Boolean); return parts.length < 2 ? undefined : `in ${parts.slice(-3, -1).join('/')}` }
const host = (address: string) => { try { return new URL(address).host.replace(/^www\./, '') } catch { return address } }

export function SessionDetails({ id, onFiles, onFolder, onPage, onTold }: { id: string; onFiles: () => void; onFolder: () => void; onPage: (shot: Shot) => void; onTold: () => void }) {
  const detail = useReal((s) => s.open[id])
  return detail ? <Inside key={id} detail={detail} onFiles={onFiles} onFolder={onFolder} onPage={onPage} onTold={onTold} /> : null
}

function Inside({ detail, onFiles, onFolder, onPage, onTold }: { detail: SessionDetail; onFiles: () => void; onFolder: () => void; onPage: (shot: Shot) => void; onTold: () => void }) {
  const { session, context, messages } = detail
  const at = useControls(detail)
  const { local } = at.model
  const engine = useLocal((s) => s.list?.engine)
  const loaded = useLocal((s) => s.list?.models)?.filter((m) => m.state === 'loaded') ?? []
  const card = useCard()
  const artifacts = useArtifacts(session.id)
  useEffect(() => { watchFolders() }, [])
  const shortening = useReal((s) => Boolean(s.shortening[session.id]))
  const answering = messages.some((m) => m.state === 'answering')
  const pages = useMemo(() => outside(messages), [messages])
  const shots = useMemo(() => new Map(shotsOf(messages).map((s) => [s.address, s])), [messages])
  // The files its model changed, the last first, each once; one put back again is not a changed one.
  const changed = useMemo(() => {
    const last = new Map<string, number>()
    for (const c of detail.changes ?? []) if (!c.undone_at && !c.whole_folder) last.set(c.path, Math.max(last.get(c.path) ?? 0, c.created_at))
    return [...last].sort((a, b) => b[1] - a[1])
  }, [detail.changes])

  const full = Math.min(100, Math.round((context.used / context.limit) * 100))
  const covered = detail.summaries.at(-1)?.upto_seq ?? 0
  const mine = local?.state === 'loaded' ? (local.needs_mb ?? 0) / 1024 : 0
  const others = loaded.filter((m) => m.id !== local?.id).reduce((n, m) => n + (m.needs_mb ?? 0), 0) / 1024
  const rest = card ? Math.max(0, card.used - mine - others) : 0
  const part = (n: number) => ({ '--d-part': `${card ? Math.min(100, (n / card.total) * 100) : 0}%` }) as React.CSSProperties
  const files = (artifacts?.length ?? 0) + changed.length

  return (
    <>
      <Fold id="session.model" title="Model">
        <Pick name="Model" lead={at.model.gone ? <span className="sess-gone"><Icon icon={TriangleAlert} size="sm" /></span> : at.model.icon ? <Icon icon={at.model.icon} size="sm" /> : <Glyph name={at.model.sign} busy={local?.state === 'loading'} tone={local?.state === 'loaded' ? 'live' : undefined} />} label={at.model.label} end={local ? STATE[local.state] : undefined} items={at.model.items} />
        {at.model.gone && <p className="sess-note">{at.model.gone}</p>}
        <FactList>
          {at.model.at && <Fact name="Runs at" title={at.model.goes}>{at.model.at}</Fact>}
          {local && <Fact name="Size">{shortSize(local.size)}</Fact>}
          {local?.tokens_per_second ? <Fact name="Speed">{`${local.tokens_per_second < 10 ? local.tokens_per_second.toFixed(1) : Math.round(local.tokens_per_second)} tokens/s`}</Fact> : null}
        </FactList>
        {at.model.account && <label className="sess-field"><span>Account</span><Pick name="Account" label={at.model.account.label} items={at.model.account.items} /></label>}
        {at.thinking && <div className="sess-field"><span>Thinking</span><Pick name="Thinking" label={at.thinking.label} items={at.thinking.items} /></div>}
        {local && <SessionSetField session={session.id} model={local.id} />}
      </Fold>

      {local && card && (
        <Fold id="session.memory" title="Memory" end={`${card.used.toFixed(1)} of ${memory(card.total)}`}>
          <div className="d-budget">
            <div className="d-budget__bar" role="img" aria-label={`Graphics memory: ${card.used.toFixed(1)} of ${memory(card.total)} in use`}>
              {mine > 0 && <span data-part="model" style={part(mine)} />}
              {others > 0 && <span data-part="agent" style={part(others)} />}
              {rest > 0 && <span data-part="aux" style={part(rest)} />}
            </div>
          </div>
          <FactList>
            <Fact name="This model">{mine > 0 ? memory(mine) : local.needs_mb ? `needs ${memory(local.needs_mb / 1024)}` : 'not measured yet'}</Fact>
            {others > 0 && <Fact name="Other models">{memory(others)}</Fact>}
            {rest >= 0.05 && <Fact name="Everything else">{memory(rest)}</Fact>}
            {engine && <Fact name="Kept free">{memory(engine.margin_mb / 1024)}</Fact>}
          </FactList>
        </Fold>
      )}

      {!at.program && (
        <Fold id="session.room" title="Conversation" end={`${full}%`}>
          <div className="d-meter" data-tone={full > 80 ? 'caution' : undefined} role="meter" aria-valuenow={full} aria-valuemin={0} aria-valuemax={100} aria-label="How full the conversation is"><span style={{ '--d-meter': `${full}%` } as React.CSSProperties} /></div>
          <p className="sess-note">{count(context.used)} of {count(context.limit)} tokens. {context.auto ? 'Demido makes it shorter by itself when it gets long.' : 'It is not made shorter by itself: that is off in Settings.'}</p>
          <div><Button size="sm" disabled={answering || shortening || messages.filter((m) => m.seq > covered).length < 4} onClick={() => void makeShorter(session.id)}>{shortening ? 'Making it shorter…' : 'Make shorter now'}</Button></div>
        </Fold>
      )}

      {at.level && (
        <Fold id="session.asks" title="When to ask you">
          <Pick name="When to ask you" lead={<Icon icon={at.level.icon} size="sm" />} label={at.level.label} items={at.level.items} />
          <p className="sess-note">{at.level.text}</p>
        </Fold>
      )}

      {at.level && !at.program && <Fold id="session.tools" title="Tools"><SessionTools session={session.id} /></Fold>}

      <Fold id="session.files" title="Files" end={files || undefined}>
        <List label="Files of this session">
          {session.folder
            ? <Row lead={<Icon icon={FolderOpen} />} title={session.folder.split(/[\\/]/).filter(Boolean).at(-1) ?? session.folder} sub={within(session.folder)} opens={false} onSelect={onFiles} menu={[
              { label: 'Open beside the conversation', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: onFiles },
              { label: 'Another folder…', disabled: answering, onSelect: onFolder },
              { label: 'Copy the path', onSelect: () => void copyText(session.folder!) },
            ]} />
            : <Row lead={<Icon icon={FolderPlus} />} title="Work in a folder…" quiet opens={false} onSelect={onFolder} />}
          {artifacts?.toReversed().map((a) => (
            <Row key={a.id} lead={<Icon icon={FileText} />} title={a.name} opens={false} onSelect={() => openArtifact(session.id, a.id, a.versions)}
              sub={a.versions > 1 ? plural(a.versions, 'version') : undefined} end={<time title={longTime(a.updated_at)}>{shortTime(a.updated_at)}</time>} />
          ))}
          {changed.slice(0, 12).map(([path, when]) => <Row key={path} lead={<Icon icon={FilePen} />} title={shownPath(path)} opens={false} onSelect={onFiles} end={<time title={longTime(when)}>{shortTime(when)}</time>} />)}
          {changed.length > 12 && <p className="sess-note">and {changed.length - 12} more it changed</p>}
        </List>
      </Fold>

      {pages.length > 0 && (
        <Fold id="session.outside" title="From outside" end={plural(pages.length, 'web page')} shut>
          <List label="Pages it read">
            {pages.slice(0, 30).map((p) => {
              const shot = shots.get(p.address)
              return <Row key={p.address} lead={<Icon icon={Globe} />} title={p.title || host(p.address)} sub={p.title ? host(p.address) : undefined} opens={false} onSelect={() => (shot ? onPage(shot) : openOutside(p.address))}
                menu={[{ label: 'Open in your own browser', onSelect: () => openOutside(p.address) }, { label: 'Copy the address', onSelect: () => void copyText(p.address) }]} />
            })}
          </List>
        </Fold>
      )}

      <Fold id="session.more" title="More" shut>
        {at.character && <div className="sess-field"><span>Character</span><Pick name="Character" label={at.character.label} items={at.character.items} /></div>}
        {at.agents && <div className="sess-field"><span>Tasks done apart</span><Pick name="Tasks done apart" label={at.agents.label} items={at.agents.items} /></div>}
        <List><Row lead={<Icon icon={ScrollText} />} title="What the model is told" opens={false} onSelect={onTold} /></List>
        <FactList><Fact name="Started" title={longTime(session.created_at)}>{shortTime(session.created_at)}</Fact><Fact name="Messages">{count(messages.length)}</Fact></FactList>
      </Fold>
    </>
  )
}
