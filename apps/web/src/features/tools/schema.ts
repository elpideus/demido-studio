/* What a tool, a prompt or a question of a server's wants to be given, as fields to fill in. A server describes it with a JSON
   Schema (2020-12): anything a person can fill in by itself is a field of its kind; the rest is written as data. Everything
   in it was written by whoever made the server. */
import type { Schema } from './kept'

/** `lines`: a list, one a line. `group`: fields of its own. `data`: what no field fits, written as JSON. */
export type Kind = 'text' | 'long' | 'number' | 'whole' | 'yes' | 'one' | 'several' | 'lines' | 'group' | 'data'
export interface Field {
  name: string
  label: string
  help?: string
  kind: Kind
  required: boolean
  /** What there is to choose from, for `one` and `several`. */
  options?: { value: unknown; label: string }[]
  /** The kind of text it is, so that the right keys and the right checks come: an email, a day. */
  input?: 'email' | 'url' | 'date' | 'datetime-local'
  least?: number
  most?: number
  /** What is there before anything is filled in. */
  first?: unknown
  /** Never shown as it is typed. */
  secret?: boolean
  /** The fields of a `group`. */
  fields?: Field[]
  /** What each line of `lines` is; and whether `data` is a list. */
  each?: 'text' | 'number' | 'whole'
  list?: boolean
}
/** What is in the fields: words as they are typed, a yes or a no, what was chosen, or the fields of a group. */
export interface Filled { [name: string]: string | boolean | string[] | Filled }

const words = (v: unknown) => (typeof v === 'string' && v.trim() ? v.trim() : undefined)
const amount = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : undefined)
const isObject = (v: unknown): v is Schema => typeof v === 'object' && v !== null && !Array.isArray(v)

/** A part of a schema that stands somewhere else in it (`#/$defs/Place`) is read from there. A few steps, never in a ring. */
function found(s: unknown, whole: Schema): Schema {
  let at = isObject(s) ? s : {}
  for (let i = 0; i < 8 && typeof at.$ref === 'string' && at.$ref.startsWith('#/'); i++) {
    const { $ref, ...beside } = at
    const there = ($ref as string).slice(2).split('/').reduce<unknown>((o, k) => (isObject(o) ? o[k.replace(/~1/g, '/').replace(/~0/g, '~')] : undefined), whole)
    if (!isObject(there)) break
    at = { ...there, ...beside }
  }
  // "This, or nothing": the way many programs write a field that may be left out.
  const some = [at.anyOf, at.oneOf].find(Array.isArray) as unknown[] | undefined
  const real = some?.filter((o) => isObject(o) && o.type !== 'null')
  if (some && real?.length === 1 && real.length < some.length) return { ...found(real[0], whole), ...Object.fromEntries(Object.entries(at).filter(([k]) => ['title', 'description', 'default'].includes(k))) }
  return at
}

function choices(s: Schema): Field['options'] {
  if (Array.isArray(s.enum)) return s.enum.filter((v) => v !== null).map((value, i) => ({ value, label: words((s.enumNames as unknown[] | undefined)?.[i]) ?? (isObject(value) || Array.isArray(value) ? JSON.stringify(value) : String(value)) }))
  const of = [s.oneOf, s.anyOf].find((o) => Array.isArray(o) && o.length && o.every((x) => isObject(x) && 'const' in x)) as Schema[] | undefined
  return of?.map((o) => ({ value: o.const, label: words(o.title) ?? String(o.const) }))
}

const INPUTS: Record<string, Field['input']> = { email: 'email', uri: 'url', url: 'url', date: 'date', 'date-time': 'datetime-local' }

/** The fields of a schema, those that must be filled in first. */
export const fieldsOf = (schema: Schema | undefined): Field[] => fieldsIn(isObject(schema) ? schema : {}, isObject(schema) ? schema : {}, 0)

/** How deep groups stand in groups before the rest is written as data. */
const DEEPEST = 2
function fieldsIn(part: Schema, whole: Schema, deep: number): Field[] {
  const top = found(part, whole)
  const must = new Set(Array.isArray(top.required) ? top.required : [])
  const all = Object.entries(isObject(top.properties) ? top.properties : {}).map(([name, raw]): Field => {
    const s = found(raw, whole)
    const type = Array.isArray(s.type) ? s.type.find((t) => t !== 'null') : s.type
    const options = choices(s)
    const items = isObject(s.items) ? found(s.items, whole) : undefined
    const many = type === 'array' && items ? choices(items) : undefined
    const field: Field = { name, label: words(s.title) ?? name, help: words(s.description), kind: 'data', required: must.has(name), first: s.default }
    if (options?.length) return { ...field, kind: 'one', options }
    if (many?.length) return { ...field, kind: 'several', options: many }
    if (type === 'boolean') return { ...field, kind: 'yes' }
    if (type === 'number' || type === 'integer') return { ...field, kind: type === 'integer' ? 'whole' : 'number', least: amount(s.minimum), most: amount(s.maximum) }
    if (type === 'string') {
      const input = INPUTS[String(s.format)]
      const long = !input && ((amount(s.maxLength) ?? 0) > 200 || s.contentMediaType !== undefined || /^(body|content|text|message|code|query|sql|markdown|prompt)$/i.test(name))
      return { ...field, kind: long ? 'long' : 'text', input, least: amount(s.minLength), most: amount(s.maxLength) }
    }
    if (type === 'array') {
      const of = items?.type
      const each = of === 'string' ? 'text' : of === 'integer' ? 'whole' : of === 'number' ? 'number' : undefined
      return each ? { ...field, kind: 'lines', each, least: amount(s.minItems), most: amount(s.maxItems) } : { ...field, list: true }
    }
    // One that may hold names nobody knows beforehand cannot be a few fields.
    if (type === 'object' && deep < DEEPEST && !isObject(s.additionalProperties)) {
      const fields = fieldsIn(s, whole, deep + 1)
      if (fields.length) return { ...field, kind: 'group', fields }
    }
    return field
  })
  return [...all.filter((f) => f.required), ...all.filter((f) => !f.required)]
}

/** Fields for names alone: the words of a prompt, the blanks of an address. */
export const plainFields = (of: { name: string; description?: string; required?: boolean; secret?: boolean; value?: string; choices?: string[] }[]): Field[] =>
  of.map((a) => ({ name: a.name, label: a.name, help: words(a.description), kind: a.choices?.length ? 'one' : 'text', options: a.choices?.map((value) => ({ value, label: value })), required: Boolean(a.required), first: a.value, secret: a.secret }))

/** What stands in the fields at first. */
export function firstIn(fields: Field[]): Filled {
  return Object.fromEntries(fields.map((f) => {
    if (f.kind === 'yes') return [f.name, f.first === true]
    if (f.kind === 'several') return [f.name, (f.options ?? []).flatMap((o, i) => (Array.isArray(f.first) && f.first.includes(o.value) ? [String(i)] : []))]
    if (f.kind === 'one') { const at = f.options?.findIndex((o) => o.value === f.first) ?? -1; return [f.name, at < 0 ? '' : String(at)] }
    if (f.kind === 'group') return [f.name, firstIn(f.fields!.map((inner) => (isObject(f.first) && inner.name in f.first ? { ...inner, first: f.first[inner.name] } : inner)))]
    if (f.first === undefined || f.first === null) return [f.name, '']
    if (f.kind === 'lines') return [f.name, Array.isArray(f.first) ? f.first.join('\n') : '']
    return [f.name, f.kind === 'data' ? JSON.stringify(f.first, null, 1) : String(f.first)]
  }))
}

/** What the fields give, or what is still to be put right, field by field. What was left empty is left out: a server is told
    nothing that the person did not say. What is wrong within a group is named with a dot: `place.floor`. */
export function givenBy(fields: Field[], filled: Filled): { args: Record<string, unknown>; wrong: Record<string, string> } {
  const args: Record<string, unknown> = {}, wrong: Record<string, string> = {}
  for (const f of fields) {
    const v = filled[f.name]
    if (f.kind === 'yes') {
      // A no that nobody was asked for is left out, unless it says other than what is usual.
      if (v || f.required || f.first === true) args[f.name] = Boolean(v)
      continue
    }
    if (f.kind === 'several') {
      const chosen = (Array.isArray(v) ? v : []).map((i) => f.options![Number(i)].value)
      if (chosen.length || f.required) args[f.name] = chosen
      continue
    }
    if (f.kind === 'group') {
      const inner = givenBy(f.fields!, isObject(v) ? (v as Filled) : {})
      // One that may be left empty, and is, wants nothing of what is in it.
      const untouched = !f.required && !Object.keys(inner.args).length && !Object.values(isObject(v) ? v : {}).some((x) => typeof x === 'string' && x.trim())
      if (untouched) continue
      for (const [name, why] of Object.entries(inner.wrong)) wrong[`${f.name}.${name}`] = why
      args[f.name] = inner.args
      continue
    }
    const said = typeof v === 'string' ? v : ''
    if (!said.trim()) {
      if (f.required) wrong[f.name] = 'This has to be filled in.'
      continue
    }
    if (f.kind === 'lines') {
      const lines = said.split('\n').map((l) => l.trim()).filter(Boolean)
      const all = f.each === 'text' ? lines : lines.map(Number)
      if (f.each !== 'text' && all.some((n) => !Number.isFinite(n) || (f.each === 'whole' && !Number.isInteger(n)))) wrong[f.name] = f.each === 'whole' ? 'Each line has to be a whole number.' : 'Each line has to be a number.'
      else if (f.least !== undefined && all.length < f.least) wrong[f.name] = `This needs at least ${f.least}, one a line.`
      else if (f.most !== undefined && all.length > f.most) wrong[f.name] = `This can have ${f.most} at most.`
      else args[f.name] = all
      continue
    }
    if (f.kind === 'one') { args[f.name] = f.options![Number(said)].value; continue }
    if (f.kind === 'data') {
      try { args[f.name] = JSON.parse(said) } catch { wrong[f.name] = 'This cannot be read as data: a text stands in "quotes", a list in [ ].' }
      continue
    }
    if (f.kind === 'number' || f.kind === 'whole') {
      const n = Number(said)
      if (!Number.isFinite(n)) wrong[f.name] = 'This has to be a number.'
      else if (f.kind === 'whole' && !Number.isInteger(n)) wrong[f.name] = 'This has to be a whole number.'
      else if (f.least !== undefined && n < f.least) wrong[f.name] = `This has to be ${f.least} or more.`
      else if (f.most !== undefined && n > f.most) wrong[f.name] = `This has to be ${f.most} or less.`
      else args[f.name] = n
      continue
    }
    if (f.least !== undefined && said.length < f.least) wrong[f.name] = `This needs at least ${f.least} characters.`
    else if (f.most !== undefined && said.length > f.most) wrong[f.name] = `This can have ${f.most} characters at most.`
    else args[f.name] = f.input === 'datetime-local' ? new Date(said).toISOString() : said
  }
  return { args, wrong }
}

/* ───────── addresses with blanks ───────── */

const BLANK = /\{([+#./;?&]?)([^{}]+)\}/g
/** The blanks of an address such as `notes://{day}` (RFC 6570). */
export const blanksOf = (address: string): string[] => [...new Set([...address.matchAll(BLANK)].flatMap((m) => m[2].split(',').map((v) => v.replace(/(\*|:\d+)$/, ''))))]
/** The address with its blanks filled in. One left empty is left out, with what stands around it. */
export function filledIn(address: string, given: Record<string, string>): string {
  return address.replace(BLANK, (_, how: string, names: string) => {
    const [start, between, named, open] = ({ '': ['', ',', false, false], '+': ['', ',', false, true], '#': ['#', ',', false, true], '.': ['.', '.', false, false], '/': ['/', '/', false, false], ';': [';', ';', true, false], '?': ['?', '&', true, false], '&': ['&', '&', true, false] } as const)[how as '+']
    const parts = names.split(',').flatMap((raw) => {
      const [, name, most] = /^(.*?)(?:\*|:(\d+))?$/.exec(raw)!
      const v = given[name]
      if (!v) return []
      const said = most ? v.slice(0, Number(most)) : v
      const safe = open ? encodeURI(said) : encodeURIComponent(said)
      return [named ? `${name}=${safe}` : safe]
    })
    return parts.length ? start + parts.join(between) : ''
  })
}
