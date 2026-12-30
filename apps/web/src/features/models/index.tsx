/* Models: those on this computer, and finding new ones.
   Left: its places (on this computer, good for this computer, everything on Hugging Face or ModelScope, downloads, what
   other programs may use, the runtime), and the list of the one chosen. Middle: what is open. Right: more about it. The
   address says what is open, so a model can be opened from anywhere: `/models/here/<name>`, `/models/all/<maker>/<name>`
   (with `?at=modelscope` for one there), and `/models?model=<name>` from before. */
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { useLocation, useNavigate, useSearchParams } from 'react-router'
import { AudioLines, Box, Boxes, Brain, Cpu, Download as DownloadIcon, Ellipsis, Eye, FolderOpen, FolderOutput, Globe, HardDrive, History, Link, RefreshCw, Search, Settings, Share2, Sparkles, Wrench } from 'lucide-react'
import type { Feature } from '@/app/registry'
import { showSettings } from '@/app/settings-at'
import { isAddress, PLACES, useDownloads, type Download, type HubPlace, type Search as HubSearch } from '@/data/hub'
import { readLocal, useLocal, type LocalModel } from '@/data/local-models'
import { lookForNewer, useCare, watchCare } from '@/data/model-care'
import { useSetting, setSetting } from '@/data/settings'
import { Button, Empty, Icon, Menu, Segmented, Signal, Skeleton, type MenuEntry } from '@/ui'
import { plural, shortSize } from '@/ui/format'
import { Find, Group, List, Place, Some, type Filter } from '@/ui/list'
import { Main, Screen, Side } from '@/ui/screen'
import { useSearched } from '@/ui/searched'
import { AddressDialog } from './address'
import { ComingRow, DownloadsMain } from './downloads'
import { FoldersDialog } from './folders'
import { GiveMain } from './give'
import { HubDetails, HubMain, HubRow, under, unfinished, useHubModel, useHubSearch } from './hub'
import { DeleteDialog, LocalDetails, LocalMain, LocalRow, useLocalMenu, type Asked } from './local'
import { MoveDialog } from './move'
import { RuntimeMain } from './runtime'
import { useSightOf } from './sight'
import { measuredOf, seesHere } from './words'
import './models.css'

type View = 'here' | 'fits' | 'all' | 'downloads' | 'programs' | 'runtime'
const VIEWS: View[] = ['here', 'fits', 'all', 'downloads', 'programs', 'runtime']
/** Places that are one page, without a list of their own. */
const PAGES: View[] = ['downloads', 'programs', 'runtime']
/** What a model can do, by the words the core uses. `here`: known of the models on this computer too. */
const CAPS = [
  { id: 'images', label: 'See pictures', icon: Eye, how: 'takes', here: true },
  { id: 'sound', label: 'Hear sound', icon: AudioLines, how: 'takes', here: true },
  { id: 'tools', label: 'Use tools', icon: Wrench, how: 'does', here: true },
  { id: 'thinking', label: 'Think first', icon: Brain, how: 'does', here: true },
  { id: 'embedding', label: 'Compare texts, for searching', icon: Boxes, how: 'does', here: false },
] as const
type Cap = (typeof CAPS)[number]['id']

const HUB_SORTS: { value: HubSearch['sort']; label: string }[] = [
  { value: 'measured', label: 'Tried here first' }, { value: 'trending', label: 'Rising now' }, { value: 'downloads', label: 'Most downloaded' }, { value: 'likes', label: 'Most liked' }, { value: 'updated', label: 'Newest' },
]
type LocalSort = 'measured' | 'name' | 'size'
const LOCAL_SORTS: { value: LocalSort; label: string }[] = [{ value: 'measured', label: 'Best with tools' }, { value: 'name', label: 'Name' }, { value: 'size', label: 'Largest' }]

const has = (m: LocalModel, cap: Cap) => cap === 'images' ? seesHere(m) === true : cap === 'sound' ? Boolean(m.takes?.includes('sound')) : cap === 'tools' ? (measuredOf(m)?.right ?? 0) > 0 : cap === 'thinking' ? Boolean(m.thinking?.length) : false
export function localList(models: LocalModel[], q: string, caps: readonly Cap[], sort: LocalSort): LocalModel[] {
  const words = q.toLocaleLowerCase().split(/\s+/).filter(Boolean)
  const rate = (m: LocalModel) => measuredOf(m)?.rate ?? -1
  return models.filter((m) => words.every((w) => `${m.id} ${m.folder ?? ''}`.toLocaleLowerCase().includes(w)) && caps.every((c) => has(m, c)))
    .sort((a, b) => sort === 'size' ? b.size - a.size : sort === 'measured' ? rate(b) - rate(a) || a.id.localeCompare(b.id) : a.id.localeCompare(b.id, undefined, { numeric: true }))
}

/** What the address says is open. */
export function placeOf(path: string): { view: View; id: string | null } {
  const [first = '', ...rest] = path.replace(/^\/?models\/?/, '').split('/').filter(Boolean)
  const view = (VIEWS as string[]).includes(first) ? (first as View) : 'here'
  const id = rest.map((p) => { try { return decodeURIComponent(p) } catch { return p } }).join('/')
  return { view, id: id && !PAGES.includes(view) ? id : null }
}
const addressOf = (view: View, id?: string | null, place: HubPlace = 'huggingface') => `/models/${view}${id ? `/${id.split('/').map(encodeURIComponent).join('/')}` : ''}${place === 'modelscope' && (view === 'fits' || view === 'all') ? '?at=modelscope' : ''}`
type Where = 'huggingface' | 'modelscope'
const WHERE: { value: Where; label: string }[] = [{ value: 'huggingface', label: PLACES.huggingface }, { value: 'modelscope', label: PLACES.modelscope }]

function SortMenu<T extends string>({ value, options, onChange }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void }) {
  return <Menu align="end" items={options.map((o) => ({ label: o.label, checked: o.value === value, onSelect: () => onChange(o.value) }))} trigger={<button type="button" className="mdl-sort" aria-label={`Sorted by: ${options.find((o) => o.value === value)?.label}`}>{options.find((o) => o.value === value)?.label}</button>} />
}

export function ModelsScreen() {
  const go = useNavigate()
  const { view, id } = placeOf(useLocation().pathname)
  const [asked, setAsked] = useSearchParams()
  // Where new models are looked for: what the address says, or else where the person looked last.
  const usual = useSetting<Where>('ui.models.where', 'huggingface')
  const where: Where = asked.get('at') === 'modelscope' ? 'modelscope' : id ? 'huggingface' : usual
  const open = useCallback((v: View, what?: string | null, replace = false, place: HubPlace = where) => go(addressOf(v, what, place), { replace }), [go, where])
  // A model on this computer asked for by name, as sessions do.
  const named = asked.get('model')
  useEffect(() => { if (named) go(addressOf('here', named), { replace: true }) }, [named, go, setAsked])

  const [q, setQ] = useSearched()
  const [caps, setCaps] = useState<Cap[]>([])
  const [folders, setFolders] = useState(false)
  const [ask, setAsk] = useState<Asked | null>(null)
  /** The models a move was asked for, and the address a model is to be taken from: `null` while neither is. */
  const [moves, setMoves] = useState<string[] | null>(null)
  const [address, setAddress] = useState<string | null>(null)
  useEffect(watchCare, [])
  const looking = useCare((s) => s.looking), newer = useCare((s) => s.newer)
  const list = useLocal((s) => s.list)
  const error = useLocal((s) => s.error)
  const downloads = useDownloads((s) => s.list)
  const coming = downloads.filter(under)
  const elsewhere = view === 'fits' || view === 'all'
  const pasted = isAddress(q)

  // On this computer.
  const localSort = useSetting<LocalSort>('ui.models.sort', 'measured')
  const mine = useMemo(() => localList(list?.models ?? [], view === 'here' ? q : '', view === 'here' ? caps.filter((c) => CAPS.find((x) => x.id === c)?.here) : [], localSort), [list, view, q, caps, localSort])
  const chosen = view === 'here' ? list?.models.find((m) => m.id === id) ?? (id ? undefined : mine[0]) : undefined
  const sight = useSightOf(chosen?.id ?? null)
  const menuOf = useLocalMenu((a) => (a.what === 'move' ? setMoves([a.id]) : setAsk(a)))

  // On Hugging Face or ModelScope. With no words: what is rising; with words: by what was tried here.
  const [sort, setSort] = useState<HubSearch['sort'] | null>(null)
  const search: HubSearch = {
    place: where, q: elsewhere ? q : '', sort: sort ?? (q.trim() ? 'measured' : 'trending'), fits: view === 'fits',
    takes: caps.filter((c) => CAPS.find((x) => x.id === c)?.how === 'takes'), does: caps.filter((c) => CAPS.find((x) => x.id === c)?.how === 'does'),
  }
  const found = useHubSearch(search, elsewhere && !pasted)
  // The first one found opens by itself, and the address does not change with every letter.
  const repo = elsewhere ? id ?? found.models?.[0]?.id ?? null : null
  const hub = useHubModel(repo, where)

  // A narrow window goes to a page only when one is chosen, not when the list changes under it.
  const page = id ? `${view}/${id}` : PAGES.includes(view) ? view : null
  const last = useRef(page ?? 'first')
  if (page) last.current = page

  const type = (text: string) => { setQ(text); if (text && PAGES.includes(view)) open('here') }
  const enter = () => { if (pasted) setAddress(q.trim()); else if (view === 'here' && mine[0]) open('here', mine[0].id); else if (elsewhere && found.models?.[0]) open(view, found.models[0].id) }
  // Down from the box goes to what was found, past the places: that is what was searched for.
  const down = (e: KeyboardEvent<HTMLElement>) => {
    const first = e.key === 'ArrowDown' && q.trim() ? e.currentTarget.closest('.scr__side')?.querySelector<HTMLElement>('.d-row') : null
    if (first) { e.preventDefault(); e.stopPropagation(); first.focus() }
  }
  const filters: (Filter | { heading: string })[] = [
    { heading: view === 'here' ? 'Models here that' : 'Models that' },
    ...CAPS.filter((c) => view !== 'here' || c.here).map((c) => ({ id: c.id, label: c.label, icon: c.icon, on: caps.includes(c.id), toggle: () => setCaps((was) => (was.includes(c.id) ? was.filter((x) => x !== c.id) : [...was, c.id])) })),
  ]
  const more: MenuEntry[] = [
    { label: 'A model from an address…', lead: <Icon icon={Link} size="sm" />, onSelect: () => setAddress('') },
    { label: looking ? 'Looking for newer versions…' : 'Look for newer versions', lead: <Icon icon={History} size="sm" />, disabled: looking || !newer?.of, onSelect: () => void lookForNewer() },
    { kind: 'sep' },
    { label: 'Move models…', lead: <Icon icon={FolderOutput} size="sm" />, disabled: !list?.models.length, onSelect: () => setMoves([]) },
    { label: 'Folders of models…', lead: <Icon icon={FolderOpen} size="sm" />, onSelect: () => setFolders(true) },
    { label: 'Look in them again', lead: <Icon icon={RefreshCw} size="sm" />, onSelect: () => void readLocal() },
    { kind: 'sep' },
    { label: 'Settings of models', lead: <Icon icon={Settings} size="sm" />, onSelect: () => showSettings(go, 'models') },
  ]

  // With none, or when they could not be read, the page itself says so.
  const here = (list ? !list.models.length : error) ? null : (
    <Group label={list ? `${plural(list.models.length, 'model')} · ${shortSize(list.models.reduce((n, m) => n + m.size, 0))}` : 'Reading them…'} end={list && list.models.length > 1 ? <SortMenu value={localSort} options={LOCAL_SORTS} onChange={(v) => setSetting('ui.models.sort', v === 'measured' ? undefined : v)} /> : undefined}>
      {!list ? <Skeleton rows={4} lead /> : (
        <>
          <Some of={mine} open={(m) => m.id === chosen?.id}>{(m) => <LocalRow key={m.id} m={m} current={m.id === chosen?.id} menu={menuOf(m)} onOpen={() => open('here', m.id)} />}</Some>
          {!mine.length && <p className="mdl-none">None here matches.</p>}
        </>
      )}
    </Group>
  )
  const at = PLACES[where]
  const there = (
    <Group label={`On ${at}`} end={<SortMenu value={search.sort} options={HUB_SORTS} onChange={setSort} />}>
      <span className="mdl-where"><Segmented small fill label="Where to look" value={where} options={WHERE} onChange={(v) => { setSetting('ui.models.where', v === 'huggingface' ? undefined : v); open(view, null, true, v) }} /></span>
      {found.error && !found.models && <Signal level="caution" actions={<Button size="sm" onClick={found.again}>Try again</Button>}>{at} could not be asked. {found.error}</Signal>}
      {!found.models && !found.error && <Skeleton rows={7} lead />}
      {found.models?.map((m) => <HubRow key={m.id} m={m} place={where} fits={view === 'all'} current={m.id === repo} onOpen={() => open(view, m.id)} />)}
      {found.models && !found.models.length && <p className="mdl-none">{found.next ? 'Not among the first: there are more.' : `Nothing on ${at} matches.`}</p>}
      {found.next && <Button className="mdl-more" variant="ghost" size="sm" disabled={found.busy} onClick={found.more}>{found.busy ? 'Asking…' : 'Show more'}</Button>}
      {found.error && found.models && <p className="mdl-none">More could not be read. {found.error}</p>}
    </Group>
  )
  const showDownload = (d: Download) => open('all', d.repo, false, d.place)

  return (
    <Screen name="models" place={last.current} start={id ? 'main' : 'list'} detailsTitle={chosen ? 'About this model' : 'About it'}
      details={chosen && list ? <LocalDetails m={chosen} folder={list.folder} onFolders={() => setFolders(true)} onMove={() => setMoves([chosen.id])} /> : elsewhere && hub.detail && repo ? <HubDetails detail={hub.detail} /> : undefined}>
      <Side icon={Box} title="Models" actions={<Menu align="end" items={more} trigger={<Button variant="ghost" size="sm" iconOnly aria-label="More for models"><Icon icon={Ellipsis} /></Button>} />}
        find={<span className="mdl-find" onKeyDownCapture={down}><Find value={q} onChange={type} onEnter={enter} label={elsewhere ? `Search ${at}, or paste an address` : 'Search models'} placeholder={elsewhere ? `Search ${at}` : 'Search'} filters={PAGES.includes(view) ? undefined : filters} onClear={() => setCaps([])} busy={elsewhere && !pasted && !found.models && !found.error} /></span>}>
        <List label="Models" className="mdl-places">
          <Place icon={HardDrive} name="On this computer" count={list?.models.length} current={view === 'here'} opens={false} onSelect={() => { if (view !== 'here') open('here') }} />
          <Place icon={Sparkles} name="Good for this computer" current={view === 'fits'} opens={false} onSelect={() => { if (view !== 'fits') open('fits') }} />
          <Place icon={Globe} name="All models" current={view === 'all'} opens={false} onSelect={() => { if (view !== 'all') open('all') }} />
          <Place icon={DownloadIcon} name="Downloads" count={downloads.filter(unfinished).length} tone="accent" current={view === 'downloads'} onSelect={() => open('downloads')} />
          <Place icon={Share2} name="For other programs" current={view === 'programs'} onSelect={() => open('programs')} />
          <Place icon={Cpu} name="Runtime" tone="caution" count={list && !list.engine.runtime ? '!' : undefined} current={view === 'runtime'} onSelect={() => open('runtime')} />
          {coming.length > 0 && view !== 'downloads' && <Group label="Coming down">{coming.map((d) => <ComingRow key={d.id} d={d} onOpen={() => open('downloads')} />)}</Group>}
          {pasted && <Group label="An address"><Place icon={Link} name="Look at what is there" opens={false} onSelect={() => setAddress(q.trim())} /></Group>}
          {pasted ? null : elsewhere ? there : here}
          {view === 'here' && q.trim() && !pasted && <Place icon={Search} name={`Search ${PLACES[usual]} for “${q.trim()}”`} opens={false} onSelect={() => open('fits')} />}
        </List>
      </Side>
      {view === 'downloads' ? <DownloadsMain onOpen={(m) => open('here', m)} onHub={showDownload} onFind={() => open('fits')} onAddress={() => setAddress('')} />
        : view === 'programs' ? <GiveMain />
        : view === 'runtime' ? <RuntimeMain onFolders={() => setFolders(true)} />
          : elsewhere ? (repo ? <HubMain key={`${where} ${repo}`} repo={repo} place={where} hub={hub} onOpen={(m) => open('here', m)} /> : <Main><div className="scr__none">{found.models && !found.models.length && <Empty icon={Search} title="Nothing found" text={caps.length || q ? 'Other words, or fewer filters, may find it.' : undefined} action={caps.length ? <Button onClick={() => setCaps([])}>Take the filters away</Button> : undefined} />}</div></Main>)
            : chosen && list ? <LocalMain key={chosen.id} m={chosen} list={list} sight={sight} menu={menuOf(chosen)} asked={ask} ask={setAsk} onRuntime={() => open('runtime')} />
              : <Main title={id ?? undefined}><div className="scr__none">
                {error && !list ? <Signal level="caution" actions={<Button size="sm" onClick={() => void readLocal()}>Try again</Button>}>The models on this computer could not be read. {error}</Signal>
                  : !list ? <Skeleton rows={5} />
                    : id ? <Empty icon={Box} title="It is not here now" text="It was deleted, renamed, or its folder is not there." action={<Button onClick={() => open('here')}>See what is here</Button>} />
                      : list.models.length ? <Empty icon={Search} title="None here matches" text="Look for it where new ones come from." action={<Button variant="primary" onClick={() => open('fits')}>Look there</Button>} />
                        : <Empty icon={Box} title="No models yet" text="A model is one file, a few gigabytes, that runs on this computer: private, and free to use. Those marked as good for this computer fit its graphics card."
                            action={<><Button variant="primary" onClick={() => open('fits')}>Find a first one</Button><Button onClick={() => setFolders(true)}>I have some already…</Button></>} />}
              </div></Main>}
      {folders && <FoldersDialog onClose={() => setFolders(false)} />}
      {moves && <MoveDialog models={moves} onClose={() => setMoves(null)} />}
      {address !== null && <AddressDialog address={address} onClose={() => setAddress(null)} onModel={(place, r) => { setAddress(null); setQ(''); open('all', r, false, place) }} onHere={(m) => { setAddress(null); setQ(''); open('here', m) }} />}
      {ask?.what === 'delete' && list?.models.some((m) => m.id === ask.id) && <DeleteDialog m={list.models.find((m) => m.id === ask.id)!} onClose={() => setAsk(null)} />}
    </Screen>
  )
}

export const feature: Feature = { id: 'models', title: 'Models', icon: Box, group: 'library', order: 0, path: 'models', Page: ModelsScreen }
