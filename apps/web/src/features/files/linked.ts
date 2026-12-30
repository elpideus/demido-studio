/* Links between notes, where a note is read in Files: `[[Another note#A heading|as it is called]]`, and pictures put into a text
   (`![[a picture.png]]`, `![](a picture.png)`). In a vault they lead where the Vault leads them; anywhere else to what is
   beside the file, then from the top of the place, then to the one that has that name. */
import { useCallback, useEffect, useMemo, useState } from 'react'
import { areThere, searchFiles } from '@/data/files'
import { listNotes } from '@/data/places'
import { isPlace, useFolderTick } from '@/data/session-files'
import { resolver } from '@/features/vault/links'
import { joined, nameOf, parentOf } from './kinds'

/** What stands before a link between notes in the address it is given while the text is drawn. */
const NOTE = '?note='
const PICTURE = /\.(png|jpe?g|gif|webp|avif|bmp|svg|ico)$/i
/** An address in the text that leads out of the folder: another site, a mail. */
const OUTSIDE = /^([a-z][a-z\d+.-]*:|\/\/)/i

export interface Target { target: string; anchor: string }
/** What a link in the drawn text leads to; null for one that is none of these. */
export function targetOf(href: string | null | undefined): (Target & { wiki: boolean }) | null {
  if (!href || OUTSIDE.test(href)) return null
  const wiki = href.startsWith(NOTE)
  let plain = wiki ? href.slice(NOTE.length) : href
  const cut = plain.indexOf('#')
  let anchor = cut < 0 ? '' : plain.slice(cut + 1)
  plain = (cut < 0 ? plain : plain.slice(0, cut)).split('?')[0]!
  try { plain = decodeURIComponent(plain) } catch { /* as it is written */ }
  try { anchor = decodeURIComponent(anchor) } catch { /* as it is written */ }
  return { target: plain, anchor, wiki }
}
/** Where a path written in a file leads, from the folder the file is in; null when that is out of the place. */
export function besideIt(path: string, to: string): string | null {
  const at: string[] = to.startsWith('/') ? [] : parentOf(path).split('/').filter(Boolean)
  for (const part of to.split('/')) {
    if (part === '..') { if (!at.length) return null; at.pop() } else if (part && part !== '.') at.push(part)
  }
  return at.length ? at.join('/') : null
}

const plainly = (s: string) => s.replace(/[\\[\]*_`<>~]/g, '\\$&')
/** The links of a line as Markdown knows them; what is code stays as it is. */
function linkedLine(line: string): string {
  return line.split(/(`+[^`]*`+)/).map((part, i) => (i % 2 ? part : part
    .replace(/!?\[\[([^\]\n]+)\]\]/g, (_, inner: string) => {
      const [to = '', ...said] = inner.split(/\\?\|/), [target = '', ...deep] = to.trim().split('#')
      const shown = said.join('|').trim() || [target, ...deep].filter(Boolean).join(' › ')
      return `[${plainly(shown)}](${NOTE}${encodeURIComponent(target)}${deep.length ? `#${encodeURIComponent(deep.at(-1)!)}` : ''})`
    })
    // A picture among words: a way to it. One that is somewhere else stays as it is, and is not loaded.
    .replace(/!(\[[^\]\n]*\]\((?!\s*<?[a-z][a-z\d+.-]*:|\s*\/\/)[^)\n]+\))/gi, '$1'))).join('')
}

export type Part = { text: string } | { picture: Target; said: string; wide: number | null }
/** A text in parts: words, and the pictures that stand in a line of their own. */
export function partsOf(text: string): Part[] {
  const out: Part[] = []
  let words: string[] = [], fence = ''
  const rest = () => { if (words.some((l) => l.trim())) out.push({ text: words.join('\n') }); words = [] }
  for (const line of text.split('\n')) {
    const mark = /^\s*(`{3,}|~{3,})/.exec(line)?.[1]
    if (mark) { if (!fence) fence = mark; else if (mark[0] === fence[0] && mark.length >= fence.length && !line.trim().slice(mark.length).trim()) fence = ''; words.push(line); continue }
    if (fence || /^( {4}|\t)/.test(line)) { words.push(line); continue }
    const wiki = /^!\[\[([^\]\n|#]+)(?:#[^\]|]*)?(?:\\?\|([^\]]*))?\]\]\s*$/.exec(line), plain = wiki ? null : /^!\[([^\]\n]*)\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)\s*$/.exec(line)
    const to = wiki ? { target: wiki[1]!.trim(), anchor: '' } : plain ? targetOf(plain[2]!) : null
    if (to && PICTURE.test(to.target)) {
      const said = (wiki ? wiki[2] : plain![1]) ?? '', wide = /(?:^|\|)(\d{2,4})(?:x\d+)?$/.exec(said)
      rest()
      out.push({ picture: { target: to.target, anchor: '' }, said: said.replace(/\|?\d{2,4}(x\d+)?$/, ''), wide: wide ? Number(wide[1]) : null })
    } else words.push(linkedLine(line))
  }
  rest()
  return out
}

/** Finds what the links of a file mean. `known`: at once, as far as that can be said without asking (`null`: there is none). */
export function useLinked(where: string, path: string, on: boolean) {
  const tick = useFolderTick(where)
  const [vault, setVault] = useState<{ where: string; find: ReturnType<typeof resolver> } | null>(null)
  useEffect(() => {
    if (!on || !isPlace(where)) return
    let alive = true
    // A place that is no vault says so, and has no list of notes.
    listNotes(where.slice(6)).then((l) => { if (alive) setVault({ where, find: resolver([...l.notes.map((n) => n.path), ...l.files]) }) }, () => { if (alive) setVault(null) })
    return () => { alive = false }
  }, [on, where, tick])
  const find = vault?.where === where ? vault.find : null
  const known = useCallback((target: string): string | null => (find ? find(target, path) : besideIt(path, target)), [find, path])
  const look = useCallback(async (target: string): Promise<string | null> => {
    if (find) return find(target, path)
    const beside = besideIt(path, target), top = besideIt('', target)
    const wanted = [...new Set([beside, beside && `${beside}.md`, top, top && `${top}.md`].filter((p): p is string => Boolean(p)))]
    const there = new Map((await areThere(where, wanted)).filter((e) => e.kind === 'file').map((e) => [e.path, e.path]))
    const near = wanted.find((p) => there.has(p))
    if (near || target.includes('/')) return near ?? null
    let far: string | null = null
    const name = nameOf(target).toLocaleLowerCase(), ends = new AbortController()
    await searchFiles(where, '', `"${name.replace(/"/g, '')}"`, { inside: false, hidden: false, longer: false }, (all) => {
      for (const s of all) if ('found' in s && s.found.entry.kind === 'file' && [name, `${name}.md`].includes(s.found.entry.name.toLocaleLowerCase()) && (!far || s.found.entry.path.length < far.length)) far = s.found.entry.path
    }, ends.signal)
    return far
  }, [find, path, where])
  return useMemo(() => ({ known, look, vault: Boolean(find) }), [known, look, find])
}
/** Where a note would be that is not there yet: beside the one that names it. */
export const besideNote = (path: string, target: string) => joined(parentOf(path), `${target.replace(/\.md$/i, '')}.md`)
