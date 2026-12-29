/* What an answer that is not finished is doing now, as the core tells it (`message.phase`, and `writing` of a session
   read in the middle of one), in a few words for the person. A core older than this window tells nothing of it. */
export type Phase = 'starting' | 'loading' | 'waiting' | 'retrying' | 'reading' | 'shortening' | 'working' | 'asking' | 'thinking' | 'writing'
export interface PhaseNow { phase: Phase; note: string | null }

const PHASES: ReadonlySet<string> = new Set<Phase>(['starting', 'loading', 'waiting', 'retrying', 'reading', 'shortening', 'working', 'asking', 'thinking', 'writing'])

/** Read from the core's news, or null when there is none, or one this window does not know. */
export function phaseOf(data: unknown): PhaseNow | null {
  const d = data as { phase?: unknown; note?: unknown } | null | undefined
  return d && typeof d.phase === 'string' && PHASES.has(d.phase) ? { phase: d.phase as Phase, note: typeof d.note === 'string' ? d.note : null } : null
}

/** In a few words. `model`: its name, for what is about it. */
export function phaseSaid({ phase, note }: PhaseNow, model: string): string {
  switch (phase) {
    case 'starting': return 'Starting'
    case 'loading': return `Loading ${model}`
    case 'waiting': return `Waiting for ${model}`
    case 'retrying': return note ?? `${model} is busy. Asked again in a moment.`
    case 'reading': return 'Reading'
    case 'shortening': return 'Making the older part of the conversation shorter'
    case 'working': return 'Working'
    case 'asking': return 'Waits for your answer'
    case 'thinking': return 'Thinking'
    case 'writing': return 'Writing'
  }
}
/** Whether something holds the answer up: said also under words that are there already. */
export const holdsUp = (p: PhaseNow | undefined | null) => Boolean(p && ['loading', 'waiting', 'retrying', 'shortening'].includes(p.phase))
