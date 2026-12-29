/* The notes as they were changed, the last first: where the Vault opens when no note is. */
import { useMemo } from 'react'
import { BookOpen, FilePlus, FileText } from 'lucide-react'
import type { NoteSummary } from '@/data/places'
import { Button, Empty, Icon, Skeleton, type MenuEntry } from '@/ui'
import { dayGroup, shortTime } from '@/ui/format'
import { Group, List, Row, Some } from '@/ui/list'

export function Lately({ notes, onOpen, onNew, menu }: { notes: NoteSummary[] | null; onOpen: (path: string) => void; onNew: () => void; menu: (path: string) => MenuEntry[] }) {
  const groups = useMemo(() => {
    const by = new Map<string, NoteSummary[]>()
    for (const n of [...(notes ?? [])].sort((a, b) => (b.modified ?? 0) - (a.modified ?? 0))) { const g = n.modified ? dayGroup(n.modified) : 'Earlier'; by.set(g, [...(by.get(g) ?? []), n]) }
    return [...by]
  }, [notes])
  return (
    <div className="app-page"><div className="app-page__inner">
      {!notes ? <Skeleton rows={8} /> : !notes.length ? <Empty icon={BookOpen} title="No notes yet" text="Write the first one, or drop Markdown files into this vault." action={<Button variant="primary" onClick={onNew}><Icon icon={FilePlus} size="sm" />New note</Button>} /> : (
        <List label="Notes, the last changed first">{groups.map(([day, list]) => (
          <Group key={day} label={day}>
            <Some of={list} first={60}>{(n) => <Row key={n.path} lead={<Icon icon={FileText} />} title={n.title} sub={[n.path.split('/').slice(0, -1).join(' › '), n.tags.slice(0, 4).map((t) => `#${t}`).join(' ')].filter(Boolean).join(' · ')} end={n.modified ? shortTime(n.modified) : undefined} onSelect={() => onOpen(n.path)} menu={menu(n.path)} />}</Some>
          </Group>
        ))}</List>
      )}
    </div></div>
  )
}
