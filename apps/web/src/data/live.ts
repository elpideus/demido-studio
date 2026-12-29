/* An answer as it is written: how the core's news of it is read, in this one place.

   A core older than this window sends the pieces of an answer and no more. A newer one also says where each piece
   belongs (how much of the text comes before it), gives the text so far with the session, and says when this window
   fell behind and missed something. All three are used where they are there, and nothing here needs them. */
import type { SessionDetail } from './real-sessions'

/** The news that some news was dropped: this window was too slow to take it. */
export const MISSED = 'events.missed'

export interface Writing { text: string; thought: string }
interface Piece extends Writing { textAt: number | null; thoughtAt: number | null }

const number = (v: unknown) => (typeof v === 'number' ? v : null)

function pieceOf(data: Record<string, unknown>): Piece {
  return { text: String(data.text ?? ''), thought: String(data.thought ?? ''), textAt: number(data.text_at), thoughtAt: number(data.thought_at) }
}
/** The text so far that comes with a session whose answer is being written, or null from a core that gives none. */
function soFarOf(detail: SessionDetail): (Writing & { message: string }) | null {
  const w = (detail as { writing?: { message?: unknown; text?: unknown; thought?: unknown } | null }).writing
  return w && typeof w.message === 'string' ? { message: w.message, text: String(w.text ?? ''), thought: String(w.thought ?? '') } : null
}

/** `have` with a piece put where it goes (`at`: how much comes before it), or null when something before it is missing.
    What was past that place is let go of: the model began its answer again from there. Not when the piece is there
    already: the session was read a moment ago and is further on than this news. */
function grow(have: string, piece: string, at: number | null): string | null {
  if (at === null) return have + piece
  // Counted in the units of a JavaScript string, which the core counts in too.
  if (at > have.length) return null
  return piece && have.startsWith(piece, at) ? have : have.slice(0, at) + piece
}

/** The answers being written, put together from their pieces. `gap` is told the session whose answer has a hole. */
export class LiveText {
  /** Pieces that came after a hole, kept until the text before them is known. */
  private ahead = new Map<string, Piece[]>()
  constructor(private gap: (session: string) => void) {}

  /** The text with one more piece. */
  add(have: Writing | undefined, message: string, session: string | null, data: Record<string, unknown>): Writing {
    const was = have ?? { text: '', thought: '' }
    const piece = pieceOf(data)
    const waiting = this.ahead.get(message)
    const now = waiting ? null : this.put(was, piece)
    if (now) return now
    this.ahead.set(message, [...(waiting ?? []), piece])
    if (session) this.gap(session)
    return was
  }

  /** The text after its session was read: what the core has of it, with the pieces that came since. */
  read(shown: (message: string) => Writing | undefined, detail: SessionDetail): { message: string; writing: Writing } | null {
    const so_far = soFarOf(detail)
    if (!so_far) return null
    const have = shown(so_far.message)
    let now: Writing = { text: so_far.text, thought: so_far.thought }
    // News that overtook the answer to the request is already further on. (Longer is not enough: it may be the answer as
    // it was before the model began it again.)
    if (have?.text.startsWith(now.text) && have.thought.startsWith(now.thought)) now = have
    const left: Piece[] = []
    for (const piece of this.ahead.get(so_far.message) ?? []) {
      const next: Writing | null = left.length ? null : this.put(now, piece)
      if (next) now = next
      else left.push(piece)
    }
    if (left.length) { this.ahead.set(so_far.message, left); this.gap(detail.session.id) } else this.ahead.delete(so_far.message)
    return { message: so_far.message, writing: now }
  }

  /** The answer is stored whole: nothing of it waits any more. */
  done(message: string) { this.ahead.delete(message) }

  private put(have: Writing, piece: Piece): Writing | null {
    const text = grow(have.text, piece.text, piece.textAt)
    const thought = grow(have.thought, piece.thought, piece.thoughtAt)
    return text === null || thought === null ? null : { text, thought }
  }
}
