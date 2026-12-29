/* The files of messages that have not gone yet (outbox.ts), kept in this browser until they have: a page may not open a
   file by itself, so one that is read again would have lost them, and a voice message cannot be said a second time. In
   IndexedDB, since this browser's other storage is for words. Where there is none, they are kept while the page is open. */
const here = new Map<string, File>()
const STORE = 'files'

let opening: Promise<IDBDatabase | null> | null = null
function database(): Promise<IDBDatabase | null> {
  return (opening ??= new Promise((resolve) => {
    try {
      const asked = indexedDB.open('demido-unsent', 1)
      asked.onupgradeneeded = () => { asked.result.createObjectStore(STORE) }
      asked.onsuccess = () => resolve(asked.result)
      asked.onerror = () => resolve(null)
    } catch { resolve(null) }
  }))
}
/** Does one thing with the kept files. `null` when it could not be done: no room, or no storage in this browser. */
async function on<T>(mode: IDBTransactionMode, what: (files: IDBObjectStore) => IDBRequest<T>): Promise<T | null> {
  const db = await database()
  if (!db) return null
  return new Promise((resolve) => {
    try {
      const asked = what(db.transaction(STORE, mode).objectStore(STORE))
      asked.onsuccess = () => resolve(asked.result)
      asked.onerror = () => resolve(null)
    } catch { resolve(null) }
  })
}

export function keepFile(key: string, file: File) {
  here.set(key, file)
  void on('readwrite', (files) => files.put(file, key))
}
export async function fileOf(key: string): Promise<File | null> {
  const file = here.get(key) ?? (await on<unknown>('readonly', (files) => files.get(key)))
  if (!(file instanceof File)) return null
  here.set(key, file)
  return file
}
export function forgetFile(key: string) {
  here.delete(key)
  if (typeof indexedDB !== 'undefined') void on('readwrite', (files) => files.delete(key))
}
/** Lets go of the files of messages that are not there any more. */
export async function forgetOthers(there: (key: string) => boolean) {
  if (typeof indexedDB === 'undefined') return
  for (const key of (await on<IDBValidKey[]>('readonly', (files) => files.getAllKeys())) ?? []) if (!there(String(key))) forgetFile(String(key))
}
