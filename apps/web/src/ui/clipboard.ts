/* Copying, in one place. A browser gives the clipboard only to the page the person is in, and a window taken out of
   Demido is a page of its own; and it gives none at all to a page read over plain HTTP, as from a phone at home. */
import { toast } from '@/data/toasts'

let used: Window | null = null
/** The person went to this window: what is copied next is copied from it. */
export const usedNow = (w: Window) => { used = w }

/** Puts words on the person's clipboard. Throws when the browser lets nothing be put there. */
export async function writeClipboard(text: string): Promise<void> {
  const w = used && !used.closed ? used : window
  try {
    await w.navigator.clipboard.writeText(text)
  } catch (refused) {
    // As browsers did before; and the keyboard goes back to where it was.
    const doc = w.document
    const was = doc.activeElement as HTMLElement | null
    const t = doc.createElement('textarea')
    t.value = text
    doc.body.append(t)
    t.select()
    const done = doc.execCommand('copy')
    t.remove()
    was?.focus({ preventScroll: true })
    if (!done) throw refused
  }
}

/** Copies words, and says so. */
export const copyText = (text: string, said = 'Copied.') =>
  writeClipboard(text).then(() => toast(said), () => toast('Not copied: this browser would not let the page write to the clipboard. Select the words and copy them yourself.', undefined, 'task-failed'))
