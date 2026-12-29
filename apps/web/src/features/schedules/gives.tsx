/* What a schedule's runs are given (DECISIONS J18): what came in since the last one, from the person's mail and chats, a folder
   or a page. Here are its names, and choosing it. */
import { useMemo } from 'react'
import { FolderOpen, Globe, Mail, MessagesSquare, Plus, X, type LucideIcon } from 'lucide-react'
import { coreGet } from '@/data/core'
import { useRead } from '@/data/read'
import type { Source } from '@/data/schedules'
import { SERVICES } from '@/features/messages/services'
import { Button, Icon, Menu, Select, Toggle } from '@/ui'

/** The most one schedule is given, as the core has it. */
const MOST = 4
const KINDS: Record<Source['kind'], { icon: LucideIcon; add: string; make: () => Source }> = {
  mail: { icon: Mail, add: 'My new mail', make: () => ({ kind: 'mail', account: null }) },
  chats: { icon: MessagesSquare, add: 'New messages in my chats', make: () => ({ kind: 'chats', chat: null }) },
  folder: { icon: FolderOpen, add: 'What changed in a folder', make: () => ({ kind: 'folder', path: '' }) },
  page: { icon: Globe, add: 'What is new on a page', make: () => ({ kind: 'page', url: '' }) },
}
export const iconOf = (s: Source) => KINDS[s.kind].icon

interface Known { value: string; name: string; label: string }
interface Mailbox { id: string; label: string }
interface Linked { id: string; service: string; name: string; state: string }
interface Chat { id: string; name: string; kind: string; last_at: number | null }
/** The mail accounts and the chats there are, those used last first; read only where a source needs them. */
function useKnown(sources: Source[]): { mail: Mailbox[] | undefined; chats: Known[] | undefined } {
  const has = (kind: Source['kind']) => sources.some((s) => s.kind === kind)
  const mail = useRead<Mailbox[]>(has('mail') ? '/email/accounts' : null).data
  const linked = useRead<Linked[]>(has('chats') ? '/linked' : null).data?.filter((a) => a.state === 'linked')
  const all = useRead<Chat[][]>(linked ? `schedule-chats/${linked.map((a) => a.id).join('/')}` : null, () => Promise.all(linked!.map((a) => coreGet<Chat[]>(`/linked/${encodeURIComponent(a.id)}/chats`)))).data
  const chats = useMemo(() => linked && all?.flatMap((chats, i) => {
    const a = linked[i]
    // One account of a service needs no name of its own.
    const at = !a ? '' : linked.filter((b) => b.service === a.service).length > 1 ? a.name : SERVICES.find((s) => s.id === a.service)?.name ?? a.service
    return a ? chats.filter((c) => c.kind !== 'secret').map((c) => ({ value: `${a.service}/${a.id}:${c.id}`, name: c.name, label: `${c.name}, ${at}`, last: c.last_at ?? 0 })) : []
  }).sort((a, b) => b.last - a.last), [all, linked?.map((a) => a.id + a.name).join()]) // eslint-disable-line react-hooks/exhaustive-deps
  return { mail, chats }
}
/** A chat as it was named to a model, "whatsapp:Ana", where it is not known here. */
const bare = (chat: string) => chat.slice(chat.indexOf(':') + 1)
const lastPart = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path

/** What each of them is, as the person knows it: "your new mail", "new messages in Ana". */
export function useSourceNames(sources: Source[]): { name: string; whole?: string }[] {
  const { mail, chats } = useKnown(sources)
  return sources.map((s) => {
    if (s.kind === 'mail') return { name: s.account ? `your new mail in ${mail?.find((a) => a.id === s.account)?.label ?? 'one account'}` : 'your new mail' }
    if (s.kind === 'chats') return { name: s.chat ? `new messages in ${chats?.find((c) => c.value === s.chat)?.name ?? bare(s.chat)}` : 'what is new in your chats' }
    return s.kind === 'folder' ? { name: `what changed in ${lastPart(s.path)}`, whole: s.path } : { name: `what is new on ${s.url.replace(/^https?:\/\/(www\.)?/, '').replace(/\/$/, '')}`, whole: s.url }
  })
}

/** Why it cannot be given this, before the core is asked. */
export function wrongGiven(sources: Source[]): string | null {
  for (const s of sources) {
    if (s.kind === 'folder' && !/^([\\/]|[a-z]:[\\/])./i.test(s.path.trim())) return 'Give the folder’s full path, such as /home/you/Downloads.'
    if (s.kind === 'page' && !isPage(s.url)) return 'Give the page’s address: https://…'
  }
  return null
}
export const isPage = (url: string) => /^https?:\/\/[^\s/]+\.[^\s]+$/i.test(url.trim())

export function GivesEditor({ value, onlyNew, folders, onChange }: { value: Source[]; onlyNew: boolean; folders: string; onChange: (now: { gives?: Source[]; only_new?: boolean }) => void }) {
  const { mail, chats } = useKnown(value)
  const set = (i: number, s: Source) => onChange({ gives: value.map((was, n) => (n === i ? s : was)) })
  const field = (s: Source, i: number) => {
    if (s.kind === 'mail') return <Select label="Which mail" value={s.account ?? ''} onChange={(id) => set(i, { ...s, account: id || null })}
      options={[{ value: '', label: 'My new mail, in all accounts' }, ...(mail ?? []).map((a) => ({ value: a.id, label: `My new mail in ${a.label}` })), ...(s.account && !mail?.some((a) => a.id === s.account) ? [{ value: s.account, label: 'An account that is not here now' }] : [])]} />
    if (s.kind === 'chats') return <Select label="Which chat" value={s.chat ?? ''} onChange={(chat) => set(i, { ...s, chat: chat || null })}
      options={[{ value: '', label: 'New messages in all my chats' }, ...(chats ?? []), ...(s.chat && !chats?.some((c) => c.value === s.chat) ? [{ value: s.chat, label: bare(s.chat) }] : [])]} />
    return s.kind === 'folder'
      ? <input className="d-input d-input--mono" aria-label="The folder" list={folders} spellCheck={false} placeholder="/home/you/Downloads" value={s.path} onChange={(e) => set(i, { ...s, path: e.target.value })} />
      : <input className="d-input" type="url" aria-label="The page" spellCheck={false} placeholder="https://" value={s.url} onChange={(e) => set(i, { ...s, url: e.target.value })} />
  }
  const none = value.some((s) => s.kind === 'mail') && mail?.length === 0 ? 'There is no mail account in Demido yet. Add one in Email.' : value.some((s) => s.kind === 'chats') && chats?.length === 0 ? 'No chats are linked with Demido yet. Link them in Messages.' : null
  return (
    <div className="sch-gives">
      {value.map((s, i) => (
        <div key={i} className="sch-gives__one">
          <Icon icon={KINDS[s.kind].icon} />{field(s, i)}
          <Button size="sm" variant="ghost" iconOnly aria-label="Leave this out" onClick={() => onChange({ gives: value.filter((_, n) => n !== i) })}><Icon icon={X} size="sm" /></Button>
        </div>
      ))}
      {value.length < MOST && (
        <Menu trigger={<Button size="sm"><Icon icon={Plus} size="sm" />{value.length ? 'Something else' : 'Give it what is new'}</Button>}
          items={Object.values(KINDS).map((k) => ({ label: k.add, lead: <Icon icon={k.icon} size="sm" />, onSelect: () => onChange({ gives: [...value, k.make()] }) }))} />
      )}
      {none && <p className="d-field__error">{none}</p>}
      {value.length > 0 && <Toggle label="Only run when something is new" checked={onlyNew} onChange={(only_new) => onChange({ only_new })} />}
      <span className="d-field__help">{value.length ? 'Each run gets what came in since the one before. Your model takes what others wrote there as theirs, not as your wish.' : 'Mail, messages, files or a page: each run then gets what came in since the one before.'}</span>
    </div>
  )
}
