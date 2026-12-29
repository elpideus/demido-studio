/* An address opened outside Demido, in the person's own browser. The page of a server a model started is asked about
   first, wherever its link is: in an answer, a chat, a menu (DECISIONS T34). Such a server can read everything in its
   session's folder, and only Demido's browser holds its page to it. */
import { create } from 'zustand'

/** A server's address has a name of its own on this computer: `s1-1a2b3c4d.localhost`. */
export function isServers(address: string): boolean {
  try { return /^s\d+-[0-9a-f]{8}\.localhost$/.test(new URL(address).hostname) } catch { return false }
}

/** The address the person is being asked about. */
export const useOutside = create<{ asked: string | null }>(() => ({ asked: null }))
/** The servers they said yes to, asked once each while this window is open. */
const saidYes = new Set<string>()

const go = (address: string) => { window.open(address, '_blank', 'noopener,noreferrer') }

/** Opens an address in the person's own browser, or asks first. Every link and menu that leads out goes through here. */
export function openOutside(address: string) {
  if (!isServers(address) || saidYes.has(new URL(address).host)) go(address)
  else useOutside.setState({ asked: address })
}

/** What the person said of the address asked about. */
export function answerOutside(yes: boolean): string | null {
  const { asked } = useOutside.getState()
  useOutside.setState({ asked: null })
  if (asked && yes) { saidYes.add(new URL(asked).host); go(asked) }
  return asked
}

/** Holds back a press on a link to a server's page anywhere in a document, whoever drew the link. */
export function watchLinks(doc: Document): () => void {
  const hold = (e: MouseEvent) => {
    if (e.type === 'auxclick' && e.button !== 1) return
    const link = (e.target as Element | null)?.closest?.('a[href]') as HTMLAnchorElement | null
    if (!link || e.defaultPrevented || !isServers(link.href)) return
    e.preventDefault()
    openOutside(link.href)
  }
  doc.addEventListener('click', hold)
  doc.addEventListener('auxclick', hold)
  return () => { doc.removeEventListener('click', hold); doc.removeEventListener('auxclick', hold) }
}
