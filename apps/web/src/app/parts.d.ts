/* The build's list of what a changed file may import by name (changeable.ts). */
declare module 'virtual:demido-parts' {
  /** The window's files, by the number an element's `data-d` names. */
  export const files: string[]
  /** Packages, Demido's pictures, and the modules a part loads when it is needed, each loaded when asked for. */
  export const parts: Record<string, () => Promise<Record<string, unknown>>>
}
