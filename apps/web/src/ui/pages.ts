/* The pages the window is drawn in: its own, and one for each window taken out of Demido (a document of its own, with
   what is in it still run from here). Who looks for something by its id, wherever it is shown, looks in all of them. */
const pages = new Set<Document>(typeof document === 'undefined' ? [] : [document])
const followers = new Set<(doc: Document) => void>()

/** A window was taken out of Demido. Returns how to say that it is gone. */
export function pageOpened(doc: Document): () => void {
  pages.add(doc)
  followers.forEach((f) => f(doc))
  return () => { pages.delete(doc) }
}

/** Calls `f` with every page there is, and with each that comes. Returns how to stop. */
export function eachPage(f: (doc: Document) => void): () => void {
  pages.forEach((doc) => f(doc))
  followers.add(f)
  return () => { followers.delete(f) }
}

/** The element with this id, in whichever page it is. */
export function byId(id: string): HTMLElement | null {
  for (const doc of pages) {
    const el = doc.getElementById(id)
    if (el) return el
  }
  return null
}
