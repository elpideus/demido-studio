/* The person's characters, kept by the core (DECISIONS E): read once, and again when one changes. */
import { create } from 'zustand'
import { coreGet, coreSend, onCoreEvent, onMissed } from './core'

/** `voice`: one of voice mode's voices, its sessions spoken in it (E7). `picture`: what its picture is, when it has one (E6).
    `greeting` and `starters`: how a session with it begins (E10). `tools`: the kinds its model may use, `null` for all that the
    settings allow (E11). */
export interface Character { id: string; name: string; about: string; model: string | null; thinking: string | null; temperature: number | null; instructions: string; voice: string | null; picture: string | null; greeting: string; starters: string[]; tools: string[] | null; created_at: number; updated_at: number }
export type NewCharacter = Omit<Character, 'id' | 'created_at' | 'updated_at' | 'picture'>

export const useCharacters = create<{ list: Character[] | null; error: string | null }>(() => ({ list: null, error: null }))

export function readCharacters(): Promise<void> {
  return coreGet<Character[]>('/characters').then((list) => useCharacters.setState({ list, error: null }), (e: Error) => useCharacters.setState({ error: e.message }))
}

let watching = false
/** Read now, and again whenever a character is made, changed or deleted. */
export function watchCharacters() {
  void readCharacters()
  if (watching) return
  watching = true
  for (const kind of ['character.made', 'character.changed', 'character.deleted']) onCoreEvent(kind, () => void readCharacters())
  onMissed(() => void readCharacters())
}

export const makeCharacter = (c: NewCharacter) => coreSend<Character>('POST', '/characters', c)
export const changeCharacter = (id: string, c: NewCharacter) => coreSend<Character>('PUT', `/characters/${encodeURIComponent(id)}`, c)
export const deleteCharacter = (id: string) => coreSend<boolean>('DELETE', `/characters/${encodeURIComponent(id)}`)

/** Two letters for its picture: the first of two words, or the first two of one. */
export function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter(Boolean)
  return (words.length > 1 ? words[0][0] + words[1][0] : (words[0] ?? '?').slice(0, 2)).toUpperCase()
}

/** Its picture's address, new whenever it changes. */
export const pictureOf = (c: Character) => (c.picture ? `/api/v1/characters/${encodeURIComponent(c.id)}/picture?at=${c.updated_at}` : null)
/** Its file: a character card (E9), downloaded. */
export const fileOf = (c: Character) => `/api/v1/characters/${encodeURIComponent(c.id)}/file`

async function sendBytes<T>(method: 'PUT' | 'POST', path: string, file: Blob): Promise<T> {
  const res = await fetch(`/api/v1${path}`, { method, headers: { accept: 'application/json', 'content-type': file.type || 'application/octet-stream' }, body: file })
  const said = await res.json().catch(() => null) as { error?: { message?: string } } | null
  if (!res.ok) throw new Error(said?.error?.message ?? `The core answered ${res.status}.`)
  return said as T
}
export const setPicture = (id: string, file: Blob) => sendBytes<Character>('PUT', `/characters/${encodeURIComponent(id)}/picture`, file)
export const removePicture = (id: string) => coreSend<Character>('DELETE', `/characters/${encodeURIComponent(id)}/picture`)
/** Brings a character in from a card (E9): what was made, and what was changed on the way. */
export const importCharacter = (file: Blob) => sendBytes<{ character: Character; notes: string[] }>('POST', '/characters/import', file)
