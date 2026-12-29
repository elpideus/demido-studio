/* Models: find one, read its card, download it, load it.
   Left: the list (what is on this computer, what is rising, everything on Hugging Face).
   Right: the model card of the one you picked, with its files and what it does on this computer. */
import { useLocal } from '@/data/local-models'
import { FoldersDialog, LocalDetail, LocalList } from './local'
import { HubDetail, HubList } from './hub'
import type { Search as HubSearch } from '@/data/hub'
import { useEffect, useState } from 'react'
import { useSearchParams } from 'react-router'
import { AudioLines, Box, Boxes, Brain, Eye, FolderOpen, Search, Wrench } from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { Brief, Button, Icon, Segmented, Select, Switch } from '@/ui'

type Capability = 'vision' | 'audio' | 'tools' | 'thinking' | 'embedding'
const CAPS: Record<Capability, { label: string; icon: LucideIcon }> = {
  vision: { label: 'Vision', icon: Eye },
  audio: { label: 'Audio', icon: AudioLines },
  tools: { label: 'Tools', icon: Wrench },
  thinking: { label: 'Thinking', icon: Brain },
  embedding: { label: 'Embedding', icon: Boxes },
}

function ModelsPage() {
  const [view, setView] = useState<'discover' | 'all' | 'mine'>('mine')
  const [q, setQ] = useState('')
  const [caps, setCaps] = useState<Capability[]>([])
  const [fitsOnly, setFitsOnly] = useState(false)
  const local = useLocal((s) => s.list)
  const [openLocal, setOpenLocal] = useState<string | null>(null)
  // A model on this computer asked for by name (`/models?model=<id>`, from a session's word about a picture).
  const [asked, setAsked] = useSearchParams()
  useEffect(() => {
    const id = asked.get('model')
    if (!id) return
    setOpenLocal(id)
    setView('mine')
    setAsked({}, { replace: true })
  }, [asked, setAsked])
  // The folders models are found in (DECISIONS K38).
  const [foldersOpen, setFoldersOpen] = useState(false)
  // Discover and All: Hugging Face, searched through the core.
  const [openHub, setOpenHub] = useState<string | null>(null)
  // What Demido measured here first (IDEAS 120); popularity a way to sort among others.
  const [hubSort, setHubSort] = useState<HubSearch['sort']>('measured')
  const hubSearch: HubSearch = {
    q,
    sort: view === 'discover' && !q.trim() ? 'trending' : hubSort,
    takes: caps.flatMap((c) => (c === 'vision' ? ['images'] : c === 'audio' ? ['sound'] : [])),
    does: caps.filter((c) => c === 'tools' || c === 'thinking' || c === 'embedding'),
    fits: fitsOnly,
  }
  return (
    <div className="app-split models">
      <aside className="app-side" aria-label="Models">
        <div className="app-side__head"><span className="d-type-headline">Models</span></div>
        <label className="d-input-wrap">
          <Icon icon={Search} />
          <input className="d-input" type="search" placeholder="Name, publisher, licence or capability" aria-label="Search models" value={q} onChange={(e) => setQ(e.target.value)} />
        </label>
        <Segmented small fill label="Show" value={view} onChange={setView} options={[{ value: 'discover', label: 'Discover' }, { value: 'all', label: 'All' }, { value: 'mine', label: 'On this computer' }]} />
        <div className="app-row" style={{ gap: 'var(--d-space-4)', paddingInline: 'var(--d-space-2)' }}>
          {(Object.keys(CAPS) as Capability[]).map((c) => {
            const on = caps.includes(c)
            return (
              <button key={c} type="button" className="d-chip" aria-pressed={on} style={{ border: 0, cursor: 'default', background: on ? 'var(--d-color-fill-selected)' : 'transparent', color: on ? 'var(--d-color-text-primary)' : undefined }} onClick={() => { setCaps(on ? caps.filter((x) => x !== c) : [...caps, c]) }}>
                <Icon icon={CAPS[c].icon} size="sm" />{CAPS[c].label}
              </button>
            )
          })}
        </div>
        <label className="d-check" style={{ paddingInline: 'var(--d-space-6)' }}><Switch label="Only what fits this computer" checked={fitsOnly} onChange={setFitsOnly} /><span className="d-check__text">Only what fits this computer</span></label>

        <div className="app-side__scroll">
          {view === 'mine' ? (
            <>
              <div className="models__sort">
                <span className="d-list__label" style={{ padding: 0 }}>{local?.models.some((m) => m.folder) ? 'In the models folders' : "In Demido's models folder"}{local ? ` · ${local.models.length}` : ''}</span>
                <Button size="sm" variant="ghost" onClick={() => setFoldersOpen(true)}><Icon icon={FolderOpen} size="sm" />Folders</Button>
              </div>
              <LocalList open={openLocal ?? local?.models[0]?.id ?? null} onOpen={setOpenLocal} />
              {foldersOpen && <FoldersDialog onClose={() => setFoldersOpen(false)} />}
            </>
          ) : (
            <>
              {view === 'discover' && !q.trim() ? <p className="d-list__label">Rising this week, on Hugging Face</p> : (
                <div className="models__sort">
                  <span className="d-type-caption d-text-tertiary">On Hugging Face</span>
                  <Select label="Sort by" value={hubSort} onChange={setHubSort} options={[{ value: 'measured', label: 'Measured here first' }, { value: 'downloads', label: 'Most downloaded' }, { value: 'trending', label: 'Rising fastest' }, { value: 'likes', label: 'Most liked' }, { value: 'updated', label: 'Updated lately' }]} />
                </div>
              )}
              <HubList search={hubSearch} open={openHub} onOpen={setOpenHub} />
            </>
          )}
        </div>
        <div className="app-side__foot">
          <Brief className="" text="Models this runtime runs (GGUF), from Hugging Face. Whether one fits is worked out from its size; the runtime measures it once it is loaded." />
        </div>
      </aside>
      {view === 'mine' ? <LocalDetail id={openLocal} /> : <HubDetail repo={openHub} />}
    </div>
  )
}

export const feature: Feature = { id: 'models', title: 'Models', icon: Box, group: 'library', order: 0, path: 'models', Page: ModelsPage }
