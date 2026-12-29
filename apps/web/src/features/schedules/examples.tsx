/* Schedules to begin with: what people often want done without them. Each can be changed before it is made; what stands in
   [brackets] is the person's to write. */
import { CalendarRange, Coins, FolderOpen, Globe, Languages, ListChecks, Mail, MessagesSquare, Newspaper, type LucideIcon } from 'lucide-react'
import type { Source, Watch, When } from '@/data/schedules'
import { Icon } from '@/ui'

export interface Example { id: string; icon: LucideIcon; name: string; /** When, in a few words. */ at: string; /** The sentence it stands for. */ said: string; what: string; when: When; gives?: Source[]; only_new?: boolean; watch?: Watch }
const WORKDAYS = [1, 2, 3, 4, 5]
export const EXAMPLES: Example[] = [
  { id: 'mail', icon: Mail, name: 'My mail, before the day starts', at: 'On weekdays at 07:30', said: 'Tell me what is in my new mail on weekdays at 7:30', when: { kind: 'weekly', days: WORKDAYS, at: '07:30' }, gives: [{ kind: 'mail', account: null }], only_new: true,
    what: 'Tell me what is in my new mail: first what wants an answer from me, and by when, then the rest in a line each. Leave out advertising.' },
  { id: 'chats', icon: MessagesSquare, name: 'What I missed in my chats', at: 'Every day at 18:00', said: 'Tell me what I missed in my chats every day at 18:00', when: { kind: 'daily', at: '18:00' }, gives: [{ kind: 'chats', chat: null }], only_new: true,
    what: 'Tell me what I missed in my chats: who asked me something, what was agreed and when, and what can wait.' },
  { id: 'week', icon: ListChecks, name: 'What the week asks of me', at: 'Every Sunday at 18:00', said: 'List what I have to do in the coming week every Sunday at 18:00', when: { kind: 'weekly', days: [7], at: '18:00' }, gives: [{ kind: 'mail', account: null }, { kind: 'chats', chat: null }],
    what: 'From my new mail and messages, list what I have to do in the coming week: appointments, deadlines and what I promised, each with its day.' },
  { id: 'news', icon: Newspaper, name: 'News on something I follow', at: 'Every day at 08:00', said: 'Search for news on something I follow every day at 8', when: { kind: 'daily', at: '08:00' },
    what: 'Search the internet for news of the last day about [what you follow]. Give me the three things that matter most, each in two sentences and with its link. Say so if there is nothing.' },
  { id: 'page', icon: Globe, name: 'A page I keep an eye on', at: 'Every day at 09:00', said: 'Tell me what is new on a page every day at 9', when: { kind: 'daily', at: '09:00' }, gives: [{ kind: 'page', url: '' }], only_new: true,
    what: 'Tell me what is new on this page, in a few sentences.' },
  { id: 'price', icon: Coins, name: 'A price I wait for', at: 'Every 6 hours', said: 'Tell me when this costs less', when: { kind: 'every', minutes: 360 }, watch: { url: '', price: { kind: 'drops' } }, what: '' },
  { id: 'files', icon: FolderOpen, name: 'New files, sorted out', at: 'Every Friday at 17:00', said: 'Look through the new files in a folder every Friday at 17:00', when: { kind: 'weekly', days: [5], at: '17:00' }, gives: [{ kind: 'folder', path: '' }], only_new: true,
    what: 'Look through the new files in this folder. Tell me what each one is, a better name for those with none that says it, and which I could delete. Change nothing yourself.' },
  { id: 'month', icon: CalendarRange, name: 'The first of the month', at: 'Every month on the 1st', said: 'Remind me of the monthly things on the first of every month at 9', when: { kind: 'monthly', on: { kind: 'day', day: 1 }, at: '09:00' },
    what: 'Remind me of what is due at the start of the month: [the rent, the meters, the bills]. One line for each.' },
  { id: 'word', icon: Languages, name: 'A word a day', at: 'Every day at 08:00', said: 'Teach me a new word every day at 8', when: { kind: 'daily', at: '08:00' },
    what: 'Teach me one word of [a language you learn]: what it means, how it is said, and a sentence with it. Take one you have not given me yet.' },
]

/** What the person still has to write: the first [bracket] of an example left in it. Brackets of their own are theirs. */
const OPEN = EXAMPLES.flatMap((e) => e.what.match(/\[[^\][]+\]/g) ?? [])
export function unwritten(what: string): { 0: string; index: number } | null {
  const open = OPEN.find((o) => what.includes(o))
  return open ? { 0: open, index: what.indexOf(open) } : null
}

export function Examples({ onPick }: { onPick: (example: Example) => void }) {
  return (
    <div className="sch-examples" role="group" aria-label="Schedules to begin with">
      {EXAMPLES.map((e) => <button key={e.id} type="button" className="sch-example" onClick={() => onPick(e)}><Icon icon={e.icon} /><span><b>{e.name}</b><small>{e.at}</small></span></button>)}
    </div>
  )
}
