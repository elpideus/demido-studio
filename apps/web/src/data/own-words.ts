/* What of a message the person wrote, and what Demido put round it for the model: which part of the window they pointed at,
   how the file they ask about is read, that a message came through a bot. The core knows the same words
   (`permissions.rs`, `own_words`), and counts none of them as the person's. */
const AFTER = ["\n\n(I pointed at this part of Demido's window:", "\n\n(I asked for this change to Demido's window before", '\n\n(This is about ', "\n\n(Demido's note: "]
const BEFORE = "(Demido's note: "

/** The person's own words, with what Demido added before and after them. The three together are the message as it is. */
export function parted(message: string): { before: string; own: string; after: string } {
  // A note at the start ends with an empty line after its bracket.
  const end = message.startsWith(BEFORE) ? message.indexOf(')\n\n') + 3 : 0
  const from = end > 2 ? end : 0
  const cuts = AFTER.map((a) => message.indexOf(a, from ? from - 2 : 0)).filter((n) => n >= 0)
  const to = Math.max(from, Math.min(message.length, ...cuts))
  return { before: message.slice(0, from), own: message.slice(from, to), after: message.slice(to) }
}
export const ownWords = (message: string) => parted(message).own
