/* What there is to know about a thing of Files, at the right: a look at it, what it is, how large, since when, where. */
import { useEffect, useState } from 'react'
import type { Place } from '@/data/places'
import { fileUrl, readText, type FolderEntry, type Listing } from '@/data/session-files'
import { Glyph, Icon } from '@/ui'
import { longTime, plural, shortSize, shortTime } from '@/ui/format'
import { Fact, FactList, Fold } from '@/ui/list'
import { joined, kindOf, parentOf, signOf } from './kinds'
import { PLACE_KIND } from './places'

/** A moment, short, and whole under the pointer. */
export const When = ({ name, at }: { name: string; at: number | null | undefined }) => (at ? <Fact name={name} title={longTime(at)}>{shortTime(at)}</Fact> : null)

/** Where it is: the folder in a line, the whole path under the pointer. Its menu copies the path. */
const Where = ({ place, path }: { place: Place; path: string }) => <Fact name="In" title={joined(place.path.replace(/\/$/, ''), path)}>{parentOf(path).split('/').at(-1) || place.name}</Fact>

const MOST_LOOK = 200_000
/** A small look at a file: the picture itself, or its first lines. Read a moment after it was chosen, so that going through a
    list with the arrows reads only where it stops. */
function Look({ where, entry }: { where: string; entry: FolderEntry }) {
  const picture = (entry.shown_as === 'image' || entry.shown_as === 'svg') && entry.size < 12_000_000
  const written = (entry.shown_as === 'markdown' || entry.shown_as === 'text' || entry.shown_as === 'html') && entry.size > 0 && entry.size < MOST_LOOK
  const [text, setText] = useState<{ of: string; text: string } | null>(null)
  const [real, setReal] = useState<string | null>(null)
  const [bad, setBad] = useState(false)
  const of = `${where}\u0000${entry.path}\u0000${entry.modified}`
  useEffect(() => { setReal(null); setBad(false) }, [of])
  useEffect(() => {
    if (!written) return
    let alive = true
    const t = window.setTimeout(() => { readText(where, entry.path, entry.size).then((o) => { if (alive) setText({ of, text: o.text.slice(0, 900) }) }, () => {}) }, 180)
    return () => { alive = false; window.clearTimeout(t) }
  }, [of, written, where, entry.path, entry.size])
  return (
    <>
      <div className="files__look" data-kind={picture && !bad ? 'picture' : written ? 'text' : 'sign'}>
        {picture && !bad ? <img src={fileUrl(where, entry.path)} alt="" decoding="async" onLoad={(e) => { const i = e.currentTarget; if (i.naturalWidth) setReal(`${i.naturalWidth} × ${i.naturalHeight}`) }} onError={() => setBad(true)} />
          : written ? <pre dir="auto">{text?.of === of ? text.text : ''}</pre>
          : <Icon icon={signOf(entry)} size="xl" />}
      </div>
      {real && <FactList><Fact name="Width and height">{real}</Fact></FactList>}
    </>
  )
}

/** One thing. `facts`: what is known of it once it is open. `look`: a small look at it, when it is not open itself. */
export function AboutEntry({ where, place, entry, facts = [], look }: { where: string; place: Place; entry: FolderEntry; facts?: [string, string][]; look?: boolean }) {
  return (
    <Fold id="files.about" title={look ? entry.name : 'About it'}>
      {look && entry.kind === 'file' && <Look where={where} entry={entry} />}
      <FactList>
        <Fact name="Kind">{kindOf(entry)}</Fact>
        {entry.kind === 'file' && <Fact name="Size" title={`${entry.size.toLocaleString('en-GB')} bytes`}>{shortSize(entry.size)}</Fact>}
        {facts.map(([name, value]) => <Fact key={name} name={name}>{value}</Fact>)}
        <When name="Changed" at={entry.modified} />
        <Where place={place} path={entry.path} />
      </FactList>
    </Fold>
  )
}

export function AboutMany({ entries }: { entries: FolderEntry[] }) {
  const files = entries.filter((e) => e.kind === 'file'), folders = entries.length - files.length
  return (
    <Fold id="files.about" title={`${entries.length} chosen`}>
      <FactList>
        {folders > 0 && <Fact name="Folders">{folders}</Fact>}
        {files.length > 0 && <Fact name="Files">{files.length}</Fact>}
        {files.length > 0 && <Fact name="Size together">{shortSize(files.reduce((n, e) => n + e.size, 0))}</Fact>}
      </FactList>
    </Fold>
  )
}

/** The folder that is shown, or the place itself at its top. */
export function AboutFolder({ place, path, listing }: { place: Place; path: string; listing: Listing | null }) {
  const files = listing?.entries.filter((e) => e.kind === 'file') ?? [], folders = (listing?.entries.length ?? 0) - files.length
  const held = place.in_step?.held
  return (
    <Fold id="files.about" title={path ? 'This folder' : 'This place'}>
      <FactList>
        {!path && <Fact name="Kind">{PLACE_KIND[place.kind]}</Fact>}
        {listing && <Fact name="In it">{listing.entries.length + listing.more ? [folders ? plural(folders, 'folder') : '', files.length ? plural(files.length + listing.more, 'file') : ''].filter(Boolean).join(', ') : 'Nothing'}</Fact>}
        {files.length > 0 && !listing?.more && <Fact name="Size of its files">{shortSize(files.reduce((n, e) => n + e.size, 0))}</Fact>}
        {path ? <Where place={place} path={path} /> : <Fact name="On the disk" title={place.path}>{place.path.split('/').filter(Boolean).at(-1) ?? place.path}</Fact>}
        {!path && place.keep_in_step && <Fact name="In step with" title={held ? `Not now. ${held.message}` : place.keep_in_step}>{held && <Glyph name="task-needs-input" tone="caution" label="Not now" />} {place.keep_in_step.split('/').filter(Boolean).at(-1)}</Fact>}
      </FactList>
    </Fold>
  )
}
