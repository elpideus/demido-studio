/* A change as it was written (a unified diff), read into its files and drawn. Which line is which follows from the counts
   in each part's own head, never from how a line begins: a line taken away that itself starts with two dashes (every
   colour and size of Demido's look does) is not the head of a file. */
import { count } from '@/ui/format'

export interface Line { kind: 'add' | 'take' | 'same' | 'note'; text: string; was?: number; now?: number }
export interface Piece { path: string; made: boolean; parts: Line[][] }

const nameIn = (l: string) => { const p = l.slice(4); return p === '/dev/null' ? null : p.replace(/^[ab]\//, '') }

export function piecesOf(diff: string): Piece[] {
  const all: Piece[] = []
  const lines = diff.split('\n')
  for (let i = 0; i < lines.length;) {
    if (lines[i].startsWith('--- ') && lines[i + 1]?.startsWith('+++ ')) {
      const before = nameIn(lines[i])
      all.push({ path: nameIn(lines[i + 1]) ?? before ?? '', made: before === null, parts: [] })
      i += 2
      continue
    }
    const head = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(lines[i])
    i++
    if (!head || !all.length) continue
    let was = Number(head[1]), now = Number(head[3])
    let wasLeft = Number(head[2] ?? 1), nowLeft = Number(head[4] ?? 1)
    const part: Line[] = []
    for (; i < lines.length && (wasLeft > 0 || nowLeft > 0 || lines[i].startsWith('\\')); i++) {
      const l = lines[i], text = l.slice(1)
      if (l.startsWith('\\')) part.push({ kind: 'note', text: text.trim() })
      else if (l.startsWith('+')) { part.push({ kind: 'add', text, now: now++ }); nowLeft-- }
      else if (l.startsWith('-')) { part.push({ kind: 'take', text, was: was++ }); wasLeft-- }
      else { part.push({ kind: 'same', text, was: was++, now: now++ }); wasLeft--; nowLeft-- }
    }
    all.at(-1)!.parts.push(part)
  }
  return all
}

/** A very long one is drawn as far as anybody reads; all of it is in the session that made it. */
const MOST = 1500
const SAID: Partial<Record<Line['kind'], string>> = { add: 'Added: ', take: 'Taken away: ' }

/** One file's lines, those added and those taken away each in their own colour and with their own sign. */
export function Lines({ piece }: { piece: Piece }) {
  let room = MOST
  const cut = piece.parts.reduce((n, p) => n + p.length, 0) - MOST
  return (
    <div className="chg__diff" role="region" tabIndex={0} aria-label={`What changed in ${piece.path}`}>
      <div className="chg__lines">
        {piece.parts.map((part, k) => {
          const shown = part.slice(0, Math.max(0, room))
          room -= part.length
          return shown.length > 0 && (
            <div key={k} className="chg__hunk">
              {shown.map((l, i) => (
                <div key={i} className="chg__line" data-kind={l.kind}>
                  <span className="chg__no" aria-hidden="true">{l.now ?? l.was ?? ''}</span>
                  <span className="chg__sign" aria-hidden="true">{l.kind === 'add' ? '+' : l.kind === 'take' ? '−' : ''}</span>
                  <code>{SAID[l.kind] && <span className="d-visually-hidden">{SAID[l.kind]}</span>}{l.text || ' '}</code>
                </div>
              ))}
            </div>
          )
        })}
        {cut > 0 && <p className="chg__cut">{count(cut)} more lines are not shown.</p>}
      </div>
    </div>
  )
}
