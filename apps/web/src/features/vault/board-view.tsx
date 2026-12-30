/* A canvas that is open in the Vault: the board (canvas.tsx) under the window's own head, with what can be done with its file. */
import { lazy, Suspense, type ReactNode } from 'react'
import { MessagesSquare, Star } from 'lucide-react'
import type { Place } from '@/data/places'
import { entryAt } from '@/features/files/kinds'
import type { FolderEntry } from '@/data/session-files'
import { Button, Icon, Skeleton, Tip } from '@/ui'
import { Main } from '@/ui/screen'
import { AboutEntry } from '@/features/files/about'
import { Naming, RenameKey, useActs, type VaultActs } from '@/features/files/acts'
import { InDetails } from '@/features/files/slot'
import type { Parts, Spot } from '@/features/files/viewer'
import { boardName } from './links'

const Canvas = lazy(() => import('./canvas'))

export function BoardView({ place, path, lead, vault, starred, onStar, asking, onAsk, onOpen, onRenamed, onGone }: {
  place: Place; path: string; lead: ReactNode; vault: VaultActs; starred: boolean; onStar: () => void; asking: boolean; onAsk: () => void
  onOpen: (e: FolderEntry, spot?: Spot) => void; onRenamed: (from: string, to: string) => void; onGone: () => void
}) {
  const where = `place:${place.id}`, entry = entryAt(path), folder = path.split('/').slice(0, -1).join('/')
  const acts = useActs({ where, place, vault, onOpen: (e) => onOpen(e), onRenamed: (from, to) => onRenamed(from, to.path), onDeleted: onGone })
  return (
    <>
      <Suspense fallback={<Main lead={lead} title={boardName(path)}><Skeleton rows={6} /></Main>}>
        <Canvas key={path} where={where} entry={entry} onOpen={onOpen} frame={(p: Parts) => (
          <>
            <Main flush lead={lead} title={acts.naming ? <Naming where={where} entry={entry} onDone={(to) => acts.renamed(path, to)} /> : boardName(path)} sub={p.state === 'Not saved' ? p.state : folder ? <span dir="auto">{folder}</span> : undefined} menu={[...p.menu, ...acts.menu([entry]).slice(1)]} actions={<>
              <Tip label={starred ? 'Take its star off' : 'Star it: it stands above the notes'} side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={starred} aria-label="Star" onClick={onStar}><Icon icon={Star} /></Button></Tip>
              <Tip label="Ask Demido about this board" side="bottom"><Button size="sm" variant="ghost" iconOnly pressed={asking} aria-label="Ask Demido about this board" onClick={onAsk}><Icon icon={MessagesSquare} /></Button></Tip>
            </>}>
              <div className="files__open" data-notice={p.notice ? '' : undefined}>{p.notice}{p.body}<RenameKey onPress={() => acts.setNaming(path)} /></div>
            </Main>
            <InDetails><AboutEntry where={where} place={place} entry={entry} facts={p.facts} /></InDetails>
          </>
        )} />
      </Suspense>
      {acts.dialogs}
    </>
  )
}
