/* What there is to know about a thing of Files, at the right: a look at it, what it is, how large, since when, where. What a
   folder comes to with all that is in it is added up only when it is asked for: that reads every folder in it. */
import { useEffect, useRef, useState } from 'react'
import { X } from 'lucide-react'
import { aboutFile, stopWork, useWork, workId, type About, type Counted } from '@/data/files'
import type { Place } from '@/data/places'
import { readText, useFolderTick, type FolderEntry, type Listing } from '@/data/session-files'
import { Button, Glyph, Icon, Tip } from '@/ui'
import { count, longTime, plural, shortSize, shortTime } from '@/ui/format'
import { Fact, FactList, Fold } from '@/ui/list'
import { joined, kindOf, parentOf, seen, signOf } from './kinds'
import { lookAt } from './list'
import { PLACE_KIND } from './places'

/** A moment, short, and whole under the pointer. */
export const When = ({ name, at }: { name: string; at: number | null | undefined }) => (at ? <Fact name={name} title={longTime(at)}>{shortTime(at)}</Fact> : null)

/** Where it is: the folder in a line, the whole path under the pointer. Its menu copies the path. */
const Where = ({ place, path }: { place: Place; path: string }) => <Fact name="In" title={seen(joined(place.path.replace(/\/$/, ''), path))}>{seen(parentOf(path).split('/').at(-1) ?? '') || place.name}</Fact>

const MOST_LOOK = 200_000
/** A small look at a file: the picture itself, or its first lines. Read a moment after it was chosen, so that going through a
    list with the arrows reads only where it stops. */
function Look({ where, entry }: { where: string; entry: FolderEntry }) {
  const url = lookAt(where, entry, 320)
  const written = (entry.shown_as === 'markdown' || entry.shown_as === 'text' || entry.shown_as === 'html') && entry.size > 0 && entry.size < MOST_LOOK
  const [text, setText] = useState<{ of: string; text: string } | null>(null)
  const [rested, setRested] = useState('')
  const [bad, setBad] = useState('')
  const of = `${where}\u0000${entry.path}\u0000${entry.modified}`
  useEffect(() => {
    let alive = true
    const t = window.setTimeout(() => {
      setRested(of)
      if (written) readText(where, entry.path, entry.size).then((o) => { if (alive) setText({ of, text: o.text.slice(0, 900) }) }, () => {})
    }, 160)
    return () => { alive = false; window.clearTimeout(t) }
  }, [of, written, where, entry.path, entry.size])
  const picture = url && bad !== of
  return (
    <div className="files__look" data-kind={picture ? 'picture' : written ? 'text' : 'sign'}>
      {picture ? rested === of && <img src={url} alt="" decoding="async" onError={() => setBad(of)} />
        : written ? <pre dir="auto">{text?.of === of ? text.text : ''}</pre>
        : <Icon icon={signOf(entry)} size="xl" />}
    </div>
  )
}

/** What the core knows of one thing beyond its line in a list: how large a picture is, when it was made. */
function useAbout(where: string, entry: FolderEntry, on: boolean): About | null {
  const [got, setGot] = useState<{ of: string; about: About } | null>(null)
  // One that is known by its path alone (a canvas that is open) is asked about again when something changed there.
  const tick = useFolderTick(where)
  const of = `${where}\u0000${entry.path}`, asked = entry.modified ?? tick
  useEffect(() => {
    if (!on) return
    let alive = true
    const t = window.setTimeout(() => { aboutFile(where, entry.path).then((about) => { if (alive) setGot({ of, about }) }, () => {}) }, 180)
    return () => { alive = false; window.clearTimeout(t) }
  }, [on, of, asked, where, entry.path])
  return got?.of === of ? got.about : null
}

/** What folders come to with all that is in them, added up when it is asked for. `plus`: files that stand beside them. */
function Whole({ where, folders, plus = 0, name = 'Size' }: { where: string; folders: string[]; plus?: number; name?: string }) {
  const of = `${where}\u0000${folders.join('\u0000')}`
  const [got, setGot] = useState<{ of: string; id: string; sum: Counted | null; bad?: string } | null>(null)
  const now = got?.of === of ? got : null
  const work = useWork((s) => (now && !now.sum ? s.list.find((w) => w.id === now.id) : undefined))
  const going = useRef<string | null>(null)
  const stop = () => { if (going.current) stopWork(going.current); going.current = null }
  // Gone from here, nobody waits for it any more.
  useEffect(() => stop, [of])
  // The button that was pressed gives way to what comes of it: the keyboard stays there, and does not begin at the top again.
  const box = useRef<HTMLSpanElement>(null), pressed = useRef(false)
  useEffect(() => { if (pressed.current && document.activeElement === document.body) box.current?.focus() }, [now])
  const ask = async () => {
    const id = workId(), sum: Counted = { files: 0, folders: 0, size: 0, part: false }
    going.current = id
    pressed.current = true
    setGot({ of, id, sum: null })
    const put = (more: Partial<{ sum: Counted; bad: string }>) => setGot((g) => (g?.id === id ? { ...g, ...more } : g))
    try {
      for (const path of folders) {
        if (going.current !== id) return
        const { counted } = await aboutFile(where, path, id)
        if (counted) { sum.files += counted.files; sum.folders += counted.folders; sum.size += counted.size; sum.part ||= counted.part }
      }
      put({ sum })
    } catch (e) { put({ bad: (e as Error).message }) } finally { if (going.current === id) going.current = null }
  }
  if (!now) return <Fact name={name}><button type="button" className="files__ask" onClick={() => void ask()}>Work it out</button></Fact>
  if (now.bad) return <Fact name={name} title={now.bad}><button type="button" className="files__ask" onClick={() => void ask()}>Try again</button></Fact>
  if (!now.sum) return (
    <Fact name={name}><span ref={box} tabIndex={-1} className="files__adding"><Glyph name="task-running" busy /> {work?.done ? `${shortSize(work.done + plus)} so far` : 'Adding up'}
      <Tip label="Stop"><Button size="sm" variant="ghost" iconOnly aria-label="Stop adding up" onClick={() => { stop(); setGot(null) }}><Icon icon={X} size="sm" /></Button></Tip></span></Fact>
  )
  const { files, folders: under, size, part } = now.sum
  return <>
    <Fact name={name} title={`${count(size + plus)} bytes${part ? '. Not all of it could be read' : ''}`}><span ref={box} tabIndex={-1}>{part ? 'At least ' : ''}{shortSize(size + plus)}</span></Fact>
    <Fact name="With all in it">{[plural(files, 'file'), under ? plural(under, 'folder') : ''].filter(Boolean).join(', ')}</Fact>
  </>
}

/** One thing. `facts`: what is known of it once it is open. `look`: a small look at it, when it is not open itself. */
export function AboutEntry({ where, place, entry: known, facts = [], look }: { where: string; place: Place; entry: FolderEntry; facts?: [string, string][]; look?: boolean }) {
  const more = useAbout(where, known, true), entry = known.modified === null && more ? more.entry : known
  return (
    <Fold id="files.about" title={look ? seen(entry.name) : 'About it'}>
      {look && entry.kind === 'file' && <Look where={where} entry={entry} />}
      <FactList>
        <Fact name="Kind">{kindOf(entry)}{entry.link ? ', a link' : ''}</Fact>
        {entry.kind === 'file' ? <Fact name="Size" title={`${count(entry.size)} bytes`}>{shortSize(entry.size)}</Fact> : <Whole where={where} folders={[entry.path]} />}
        {facts.map(([name, value]) => <Fact key={name} name={name}>{value}</Fact>)}
        {more?.width && more.height && !facts.some(([name]) => name === 'Width and height') ? <Fact name="Width and height">{more.width} × {more.height}</Fact> : null}
        <When name="Changed" at={entry.modified} />
        <When name="Made" at={more?.made} />
        <Where place={place} path={entry.path} />
      </FactList>
    </Fold>
  )
}

export function AboutMany({ where, entries }: { where: string; entries: FolderEntry[] }) {
  const files = entries.filter((e) => e.kind === 'file'), folders = entries.filter((e) => e.kind === 'folder'), size = files.reduce((n, e) => n + e.size, 0)
  return (
    <Fold id="files.about" title={`${count(entries.length)} chosen`}>
      <FactList>
        {folders.length > 0 && <Fact name="Folders">{count(folders.length)}</Fact>}
        {files.length > 0 && <Fact name="Files">{count(files.length)}</Fact>}
        {!folders.length ? <Fact name="Size together" title={`${count(size)} bytes`}>{shortSize(size)}</Fact> : <Whole where={where} folders={folders.map((e) => e.path)} plus={size} name="Size together" />}
      </FactList>
    </Fold>
  )
}

/** The folder that is shown, or the place itself at its top. */
export function AboutFolder({ where, place, path, listing }: { where: string; place: Place; path: string; listing: Listing | null }) {
  const folders = listing ? (listing.folders ?? listing.entries.filter((e) => e.kind === 'folder').length) : 0, all = listing ? (listing.all ?? listing.entries.length + listing.more) : 0, files = all - folders
  const held = place.in_step?.held
  return (
    <Fold id="files.about" title={path ? 'This folder' : 'This place'}>
      <FactList>
        {!path && <Fact name="Kind">{PLACE_KIND[place.kind]}</Fact>}
        {listing && <Fact name="In it">{all ? [folders ? plural(folders, 'folder') : '', files ? plural(files, 'file') : ''].filter(Boolean).join(', ') : 'Nothing'}</Fact>}
        {files > 0 && listing?.size !== undefined && <Fact name="Size of its files" title={`${count(listing.size)} bytes`}>{shortSize(listing.size)}</Fact>}
        {folders > 0 && <Whole where={where} folders={[path]} name="Size with all in it" />}
        {path ? <Where place={place} path={path} /> : <Fact name="On the disk" title={place.path}>{place.path.split('/').filter(Boolean).at(-1) ?? place.path}</Fact>}
        {!path && place.keep_in_step && <Fact name="In step with" title={held ? `Not now. ${held.message}` : place.keep_in_step}>{held && <Glyph name="task-needs-input" tone="caution" label="Not now" />} {place.keep_in_step.split('/').filter(Boolean).at(-1)}</Fact>}
      </FactList>
    </Fold>
  )
}
