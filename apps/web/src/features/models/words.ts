/* What is said of a model in few words: its name and its size apart, how much it holds, whether it fits, how it did when
   it was tried here. Nothing here draws, so it is tested as it is. */
import type { HubQuant, Machine } from '@/data/hub'
import type { LocalModel } from '@/data/local-models'

/** Memory, which the core counts in MiB. */
export const gb = (mib: number) => `${(mib / 1024).toFixed(1)} GB`
export const tokens = (n: number) => `${n.toLocaleString('en-GB')} tokens`
/** How many numbers a model is made of: "7.2 billion", "270 million". */
export const numbers = (n: number) => (n >= 1e9 ? `${(n / 1e9).toFixed(n >= 1e10 ? 0 : 1)} billion` : `${Math.round(n / 1e6)} million`)
/** The same, for the end of a line: "7.2B", "270M". */
export const numbersShort = (n: number) => (n >= 1e9 ? `${(n / 1e9).toFixed(n >= 1e10 ? 0 : 1)}B` : `${Math.round(n / 1e6)}M`)
/** A wait in words, rounded up: "5 min", "40 s". */
export const wait = (seconds: number) => (seconds > 90 ? `${Math.ceil(seconds / 60)} min` : `${Math.round(seconds)} s`)
export const day = (at: number | string) => new Date(at).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: new Date(at).getFullYear() === new Date().getFullYear() ? undefined : 'numeric' })

const QUANT = /^(.+?)[-._ ]((?:UD[-_])?(?:I?Q\d(?:_[A-Z0-9]+)*|TQ\d_\d|BF16|F16|F32|MXFP4(?:_[A-Z]+)?))$/i
/** A model's name without the size its file is packed to, and that size: two things, though a file's name says them in one. */
export function nameOf(id: string): { name: string; pack: string | null } {
  const at = QUANT.exec(id)
  return at ? { name: at[1]!, pack: at[2]! } : { name: id, pack: null }
}
/** A repository's model by its name: without its maker, and without the word for the kind of file. */
export const repoName = (repo: string) => (repo.split('/').at(-1) ?? repo).replace(/[-_.]GGUF$/i, '')

export function stateOf(m: LocalModel, waiting?: 'loading' | 'unloading'): { glyph: string; words: string; live: boolean; busy: boolean } {
  if (waiting === 'unloading') return { glyph: 'model-loading', words: 'Unloading', live: false, busy: true }
  if (waiting === 'loading' || m.state === 'loading') return { glyph: 'model-loading', words: 'Loading', live: false, busy: true }
  return m.state === 'loaded' ? { glyph: 'model-loaded', words: 'Loaded', live: true, busy: false } : { glyph: 'model-unloaded', words: 'Not loaded', live: false, busy: false }
}

/** How a model did at its trial of tools (L30), in the words chosen for it: what Demido recommends models by (IDEAS 120). */
export function measuredOf(m: LocalModel): { right: number; of: number; rate: number } | null {
  if (!m.tried) return null
  const [a, b] = [m.tried.asks[m.tried.ask] ?? [0, 0], m.tried.asks_next[m.tried.ask_next] ?? [0, 0]]
  const [right, of] = [a[0] + b[0], a[1] + b[1]]
  return of > 0 ? { right, of, rate: right / of } : null
}

/** Whether it sees: `null` while that is not known. */
export const seesHere = (m: LocalModel) => (m.takes?.includes('images') || m.vision_part ? true : m.takes ? false : null)

/** What a model on this computer is worth knowing for, in the line under its name. */
export function traits(m: LocalModel): string[] {
  const tried = measuredOf(m)
  return [
    tried ? `tools ${tried.right} of ${tried.of}` : null,
    seesHere(m) ? 'sees' : null,
    m.takes?.includes('sound') ? 'hears' : null,
    m.thinking?.length ? 'thinks' : null,
    m.folder ? `in ${m.folder.split(/[\\/]/).filter(Boolean).at(-1)}` : null,
  ].filter((t): t is string => Boolean(t))
}

/** The runtime's name without the build it already says: `llama.cpp b1 (Vulkan) (b1)` is `llama.cpp b1 (Vulkan)`. */
export const runtimeName = (said: string) => said.replace(/ \(([^()]+)\)$/, (all, build: string, at: number) => (said.slice(0, at).includes(build) ? '' : all))

/** A file far too small to be a model: what is left of a download that broke off, or no model at all. */
export const notWhole = (m: Pick<LocalModel, 'size'>) => m.size < 1024 * 1024

export const FIT = { fits: 'Fits', slow: 'Slow here', no: 'Too big' } as const
/** How one size of a model would stand on this computer, in a few words. */
export function fitOf(q: Pick<HubQuant, 'fits' | 'needs_mb'>, machine: Machine): string {
  if (q.fits === 'no') return 'Too big for this computer'
  if (q.fits === 'slow') return machine.card_mb > 0 ? 'Part of it on the processor: slow' : 'On the processor: slow'
  return `Fits, with ${gb(Math.max(0, machine.card_mb - machine.margin_mb - q.needs_mb))} to spare`
}
/** The same in full. */
export function fitWhy(fit: HubQuant['fits'], machine: Machine): string {
  if (fit === 'fits') return `Fits on the graphics card (${gb(machine.card_mb)}), with ${gb(machine.margin_mb)} kept free.`
  if (fit === 'slow') return machine.card_mb > 0 ? 'Too large for the graphics card alone: part of it would run on the processor, several times slower.' : 'There is no graphics card Demido can use, so it would run on the processor, slowly.'
  return 'Too large for this computer, even with part of it on the processor.'
}

/** Bytes a second, from what was told of a download lately: `null` until there is enough to say it from. */
export function rateOf(told: readonly (readonly [at: number, done: number])[]): number | null {
  const [first, last] = [told[0], told.at(-1)]
  if (!first || !last || last[0] - first[0] < 1000 || last[1] <= first[1]) return null
  return ((last[1] - first[1]) * 1000) / (last[0] - first[0])
}
/** How long the rest takes, roughly: "about 4 min left". */
export function leftOf(bytes: number, rate: number): string {
  const s = bytes / rate
  return s < 60 ? 'less than a minute left' : s < 5400 ? `about ${Math.round(s / 60)} min left` : `about ${Math.round(s / 3600)} h left`
}
