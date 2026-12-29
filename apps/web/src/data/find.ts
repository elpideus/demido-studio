/* Finding by a person's own words: capitals and accents do not matter, every word has to be there, and a word counts from
   its start ("pin" finds "Pinned", not "typing"). One way for every list that is searched in the window. */
export const plain = (s: string) => s.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '')
const split = (s: string) => plain(s).split(/[^\p{L}\p{N}]+/u).filter(Boolean)

/** How well something answers to the words: 0 for not at all. Its name's start comes before the middle of its name, that
    before the other words for it or about it. */
export function answers(words: string, name: string, also = ''): number {
  const all = split(words)
  if (!all.length) return 0
  const n = plain(name), about = split(also)
  if (!all.every((w) => n.includes(w) || about.some((x) => x.startsWith(w)))) return 0
  return n.startsWith(all[0]) ? 3 : n.includes(all[0]) ? 2 : 1
}
