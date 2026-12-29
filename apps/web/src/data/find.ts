/* Finding by a person's own words: capitals and accents do not matter, every word has to be there, and a word counts from
   its start ("pin" finds "Pinned", not "typing"). One way for every list that is searched in the window. */
export const plain = (s: string) => s.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '')
const split = (s: string) => plain(s).split(/[^\p{L}\p{N}]+/u).filter(Boolean)

/** Words a person puts round the one they mean ("where are my files", "make it quieter"): they have to be there only when
    there is no other. */
const AROUND = new Set('a an and are be can disable do does enable for from how i in is it its make me my of off on or please put set show stop that the this to turn want what when where which with you your'.split(' '))

/** How well something answers to the words: 0 for not at all. Its name's start comes before the middle of its name, that
    before the other words for it or about it. */
export function answers(words: string, name: string, also = ''): number {
  const all = split(words), n = plain(name), about = split(also)
  const by = (of: string[]) => (!of.length || !of.every((w) => n.includes(w) || about.some((x) => x.startsWith(w))) ? 0 : n.startsWith(of[0]) ? 3 : n.includes(of[0]) ? 2 : 1)
  return by(all) || by(all.filter((w) => !AROUND.has(w)))
}

/** How good an answer something is, from 0 to 100, by the numbers the core gives what it finds (search_all.rs), so that
    both can stand in one list: its whole name, its name's start, the starts of the words in it, somewhere in it, and
    `other` for words that are said about it, when those say it better. */
export function score(words: string, name: string, also = '', other = 45): number {
  if (!answers(words, name, also)) return 0
  const n = split(name), all = split(words), typed = all.join(' '), whole = n.join(' ')
  const named = whole === typed ? 100 : whole.startsWith(typed) ? 90 : all.every((w) => n.some((x) => x.startsWith(w))) ? 80 : all.every((w) => plain(name).includes(w)) ? 65 : 0
  return named && !(other > named && answers(words, '', also)) ? named : other
}

/** Whether a word is another, or its beginning, but for one letter: another one, one too many, one too few, or two that
    changed places. The first is as typed, and a short word has to be right. As the core has it (search_all.rs). */
export function isNear(typed: string, other: string): boolean {
  if (typed.length < 5 || other.length + 1 < typed.length || typed[0] !== other[0]) return false
  let at = 0
  while (at < typed.length && typed[at] === other[at]) at++
  const t = typed.slice(at), o = other.slice(at)
  return !t || o.slice(1).startsWith(t.slice(1)) || o.slice(1).startsWith(t) || o.startsWith(t.slice(1)) || (t.length > 1 && o.length > 1 && t[0] === o[1] && t[1] === o[0] && o.slice(2).startsWith(t.slice(2)))
}
/** The words of a name that are one letter other than what was typed, when each word typed is in it or near one of its own. */
export function near(words: string, name: string): string[] | null {
  const own = split(name), n = plain(name)
  const found = split(words).filter((w) => !n.includes(w)).map((w) => own.find((x) => isNear(w, x)))
  return found.length && found.every((x) => x !== undefined) ? (found as string[]) : null
}

/** A text in pieces, those that were searched for marked: `words` as typed (a phrase in quotes is one, a word with a minus
    is none), and `also` as they are. Capitals and accents do not matter. */
export function pieces(text: string, words: string, also: readonly string[] = []): [string, boolean][] {
  const wanted = [...words.matchAll(/(-?)(?:[a-z]+:(?=\S))?(?:"([^"]*)"|(\S+))/gi)].filter((m) => !m[1] && !/^[a-z]+:/i.test(m[0])).map((m) => plain(m[2] ?? m[3] ?? '').trim())
  const all = [...new Set([...wanted.flatMap((w) => (text && plain(text).includes(w) ? [w] : split(w))), ...also.map(plain)])].filter(Boolean)
  // Where each letter of the plain text is in the text itself.
  let flat = ''
  const from: number[] = []
  let i = 0
  for (const c of text) { for (const p of plain(c)) { flat += p; from.push(i) } i += c.length }
  from.push(text.length)
  const marks: [number, number][] = []
  for (const w of all) for (let at = flat.indexOf(w); at >= 0; at = flat.indexOf(w, at + w.length)) {
    // One letter alone is marked where a word begins, not in every word that has it.
    if (w.length > 1 || !/[\p{L}\p{N}]/u.test(flat[at - 1] ?? ' ')) marks.push([from[at], from[at + w.length]])
  }
  marks.sort((a, b) => a[0] - b[0])
  const out: [string, boolean][] = []
  let done = 0
  for (const [a, b] of marks) {
    if (b <= done) continue
    const start = Math.max(a, done)
    if (start > done) out.push([text.slice(done, start), false])
    if (out.at(-1)?.[1]) out.at(-1)![0] += text.slice(start, b)
    else out.push([text.slice(start, b), true])
    done = b
  }
  if (done < text.length) out.push([text.slice(done), false])
  return out
}
