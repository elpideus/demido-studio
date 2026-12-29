/* The pages the window is drawn in: its own, and one for each window taken out of Demido (a document of its own, with
   what is in it still run from here). Who looks for something by its id, wherever it is shown, looks in all of them. */
const pages = new Set<Document>(typeof document === 'undefined' ? [] : [document])

/** A window was taken out of Demido. Returns how to say that it is gone. */
export function pageOpened(doc: Document): () => void {
  pages.add(doc)
  return () => { pages.delete(doc) }
}

/** The element with this id, in whichever page it is. */
export function byId(id: string): HTMLElement | null {
  for (const doc of pages) {
    const el = doc.getElementById(id)
    if (el) return el
  }
  return null
}
