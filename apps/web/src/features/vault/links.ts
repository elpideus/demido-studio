/* Links between notes, as the core follows them, and places in a note's text. */

const enc = (path: string) => path.split('/').map(encodeURIComponent).join('/')
export const noteUrl = (place: string, path: string) => `/vault/${encodeURIComponent(place)}${path ? `/${enc(path)}` : ''}`
export const noteName = (path: string) => path.slice(path.lastIndexOf('/') + 1).replace(/\.md$/i, '')
export const isNote = (path: string) => /\.md$/i.test(path)
export const isBoard = (path: string) => /\.canvas$/i.test(path)
/** What the Vault opens itself: a note, or a canvas. */
export const isOurs = (path: string) => isNote(path) || isBoard(path)
export const boardName = (path: string) => path.slice(path.lastIndexOf('/') + 1).replace(/\.canvas$/i, '')
export const calledBy = (path: string) => (isBoard(path) ? boardName(path) : noteName(path))

/** Which file a link means, read as the core reads it (`vaults/index.rs`): the path from the root, then from the
    note's folder, then by name whatever its capitals, the one beside the note first, then the shortest path. */
export function resolver(paths: string[]) {
  const files = new Set(paths)
  const names = new Map<string, string[]>()
  // A Mac writes an accent apart from its letter in a name; it is typed as one letter.
  const small = (p: string) => p.normalize('NFC').toLowerCase()
  const name = (p: string) => small(p.slice(p.lastIndexOf('/') + 1))
  for (const p of paths) {
    const n = name(p)
    names.set(n, [...(names.get(n) ?? []), p])
    if (n.endsWith('.md')) names.set(n.slice(0, -3), [...(names.get(n.slice(0, -3)) ?? []), p])
  }
  const folder = (p: string) => (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '')
  const normal = (p: string) => {
    const out: string[] = []
    for (const part of p.split('/')) {
      if (!part || part === '.') continue
      if (part === '..') { if (!out.length) return null; out.pop() } else out.push(part)
    }
    return out.join('/')
  }
  return (target: string, from: string): string | null => {
    const t = target.trim().replace(/^\/+/, '')
    if (!t) return files.has(from) ? from : null
    const exact = (p: string) => (files.has(p) ? p : files.has(`${p}.md`) ? `${p}.md` : null)
    const direct = exact(t)
    if (direct) return direct
    const beside = normal(`${folder(from)}/${t}`)
    if (beside && exact(beside)) return exact(beside)
    const lower = small(t)
    let found = [...(names.get(name(lower)) ?? [])]
    if (lower.includes('/')) found = found.filter((p) => small(p).endsWith(lower) || small(p).endsWith(`${lower}.md`))
    found.sort((a, b) => Number(folder(b) === folder(from)) - Number(folder(a) === folder(from)) || a.split('/').length - b.split('/').length || a.length - b.length || a.localeCompare(b))
    return found[0] ?? null
  }
}

/** The name a link to a note would use, from another: its own name when that leads there, else its path. */
export function linkName(to: string, from: string, resolve: (t: string, f: string) => string | null): string {
  const bare = to.replace(/\.md$/i, '')
  const short = bare.slice(bare.lastIndexOf('/') + 1)
  return resolve(short, from) === to ? short : bare
}

/** A byte offset of a UTF-8 text (as the core gives places) as a place in the JavaScript string. */
export function fromBytes(text: string, bytes: number): number {
  const enc = new TextEncoder()
  let count = 0
  for (let i = 0; i < text.length; i++) {
    if (count >= bytes) return i
    const code = text.codePointAt(i)!
    count += enc.encode(String.fromCodePoint(code)).length
    if (code > 0xffff) i++
  }
  return text.length
}

/** Where a line begins, counted from 1. */
export function lineStart(text: string, line: number): number {
  let at = 0
  for (let n = 1; n < line; n++) { const end = text.indexOf('\n', at); if (end < 0) return at; at = end + 1 }
  return at
}

export interface Heading { level: number; text: string; line: number }
/** The headings of a text as it stands, also while it is written; what is inside a block of code is none. */
export function headingsOf(text: string): Heading[] {
  const out: Heading[] = []
  const lines = text.split('\n')
  let fence = '', i = 0
  if (/^---\s*$/.test(lines[0] ?? '')) { const end = lines.findIndex((l, n) => n > 0 && /^---\s*$/.test(l)); if (end > 0) i = end + 1 }
  for (; i < lines.length; i++) {
    const l = lines[i]!, mark = /^\s*(`{3,}|~{3,})/.exec(l)?.[1]
    if (mark) { if (!fence) fence = mark; else if (mark[0] === fence[0] && mark.length >= fence.length) fence = ''; continue }
    if (fence) continue
    const h = /^(#{1,6})\s+(.+?)\s*#*\s*$/.exec(l)
    if (h) out.push({ level: h[1]!.length, text: h[2]!.replace(/!?\[\[(?:[^\]|]*\|)?([^\]]*)\]\]/g, '$1').replace(/[*_`]/g, ''), line: i + 1 })
  }
  return out
}

/** Words as a person counts them: a word between spaces, or a letter of a writing that puts none between words. */
export const wordsIn = (text: string) => (text.match(/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}]|[^\s\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}]*[\p{L}\p{N}][^\s\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}]*/gu) ?? []).length
