/* How an update stands, in words, and its notes as a person reads them. Nothing here draws or asks. */
import { shortSize } from '@/ui/format'
import type { Installing, UpdatesNow } from './store'

/** A version without what the build adds after a plus: a mark of the source, which says nothing to a person. */
export const versionName = (v: string) => v.replace(/\+.*$/, '')

const STEP: Record<Installing['step'], string> = { downloading: 'Downloading', checking: 'Checking that it comes from the project', unpacking: 'Unpacking', trying: 'Trying it on a copy of your data', waiting: 'Waiting for what is being answered', replacing: 'Putting it in place', restarting: 'Starting again' }
export function stepOf(i: Installing): string {
  if (i.step !== 'downloading' || !i.done) return `${STEP[i.step]}…`
  return `${STEP.downloading}: ${shortSize(i.done)}${i.total ? ` of ${shortSize(i.total)}` : ''}`
}
/** How far it is, of 100. Null: the step does not say. */
export const partOf = (i: Installing) => (i.step === 'downloading' && i.total ? Math.min(100, (i.done / i.total) * 100) : null)

/** Whether this Demido installs what is offered by itself. */
export const installs = (now: UpdatesNow) => now.how === 'itself' && !now.why_not && Boolean(now.offered?.installable)

export interface Standing { glyph: string; busy?: boolean; tone?: 'live' | 'caution'; title: string; text: string }
export function standing(now: UpdatesNow): Standing {
  const { offered: o, installing: i } = now
  if (i) return { glyph: 'task-running', busy: true, title: `${now.before?.version === i.version ? 'Going back to' : 'Installing'} version ${versionName(i.version)}`, text: stepOf(i) }
  if (now.checking) return { glyph: 'task-running', busy: true, title: 'Looking for a newer version…', text: 'One small question to the project’s releases on GitHub.' }
  if (o) {
    return {
      glyph: 'task-needs-input', tone: 'live', title: `Version ${versionName(o.version)} is there`,
      text: installs(now)
        ? 'Demido checks that it comes from the project, tries it, puts it in place and starts again. What is being answered then is let finish first.'
        : now.why_not ?? 'Its release has nothing for this system that Demido installs by itself. Its page says how to get it.',
    }
  }
  if (now.problem) return { glyph: 'task-failed', tone: 'caution', title: 'The last try did not work', text: 'What went wrong is below. This version goes on working.' }
  if (now.checked_at) return { glyph: 'task-done', title: 'You have the newest version', text: now.why_not ?? '' }
  return { glyph: 'task-pending', title: 'Not looked for a newer version yet', text: now.why_not ?? (now.check ? 'Demido looks ten minutes after it starts, and then once a day.' : 'Demido does not look by itself. You can look now.') }
}

/** The notes of a release without what only its makers read: marks of the source, and the link that compares two of them. */
export function plainNotes(notes: string): string {
  return notes
    .replace(/<!--[\s\S]*?-->/g, '')
    .split('\n')
    .filter((line) => !/^\s*\**Full Changelog\**\s*:/i.test(line))
    .map((line) => line.replace(/^(\s*[-*]\s+)`?(?=[0-9a-f]*\d)(?=\d*[a-f])[0-9a-f]{7,40}`?[:\s]+/, '$1').replace(/\s*\(`?(?=[0-9a-f]*\d)(?=\d*[a-f])[0-9a-f]{7,40}`?\)\s*$/, ''))
    .join('\n')
    .trim()
}
