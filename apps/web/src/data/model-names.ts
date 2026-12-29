/* What a model is called: the name a person knows it by, never its id, which is only for the core. */
import { ownParts, useOwnServers } from './own-servers'
import { modelName, useProviders } from './providers'

const QUANT = /^(.+?)[-._ ]((?:UD[-_])?(?:I?Q\d(?:_[A-Z0-9]+)*|TQ\d_\d|BF16|F16|F32|MXFP4(?:_[A-Z]+)?))$/i
/** A model's name without the size its file is packed to, and that size: two things, though a file's name says them in one. */
export function nameOf(id: string): { name: string; pack: string | null } {
  const at = QUANT.exec(id)
  return at ? { name: at[1]!, pack: at[2]! } : { name: id, pack: null }
}

/** A name made of a provider's id, for a model whose name is not known: "claude-sonnet-5-6" is "Claude Sonnet 5.6". */
function spelled(id: string): string {
  const words = id.slice(id.lastIndexOf('/') + 1).replace(/(?<=-\d{1,2})-(?=\d{1,2}(-|$))/g, '.').split('-')
  return words.map((w) => (/^[^\Waeiouy\d_]+$/i.test(w) ? w.toUpperCase() : w.charAt(0).toUpperCase() + w.slice(1))).join(' ')
}

/** A model by its name, never by its id: that is only for the core. */
export function called(model: string): string {
  if (!model.includes('/')) return nameOf(model).name
  const name = modelName(model)
  return name === model.slice(model.indexOf('/') + 1) && !ownParts(model) ? spelled(name) : name
}
/** The same, drawn again when the providers or the person's servers are read. */
export function useCalled(): (model: string) => string {
  useProviders((s) => s.providers)
  useOwnServers((s) => s.servers)
  return called
}
