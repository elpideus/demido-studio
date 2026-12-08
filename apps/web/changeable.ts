/* Demido adapts (DECISIONS I21): the build's part of changing the window while it runs.

   The person asks for a change ("move this button to the bottom right") and a model writes a new version of the one
   file it touches. The core compiles that file, and the window swaps it in while it runs (src/app/swap.tsx). For that,
   this build:

   - registers every module of the window as it loads, by its path, so a changed file can import what it needs from
     the window as it is running (the same React, the same stores);
   - draws every component a .tsx file exports through a swap point: the component keeps its name, and draws Demido's
     own version, or the changed one while a change is on;
   - marks every element a file writes with where it is written (`data-d="<file>:<line>"`), so the person can point at
     a part of the window and the model is told which file and line it is;
   - ships the window's source beside the build (`demido-source.json`), which the model reads and the core compiles.

   Lines stay where they were (only the end of a file gets new lines), so the source maps stay right without a map of
   their own. */
import { parseSync } from 'vite'
import type { Plugin } from 'vite'
import { createHash } from 'node:crypto'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, join, relative, sep } from 'node:path'

/** Files a change does not take: what swaps changes in, the entry, and the registry the build fills in. */
export const FIXED = ['src/app/swap.tsx', 'src/main.tsx', 'src/app/registry.ts']
/** Elements too small or too many to mark: what is inside a drawing, and what is never pointed at. */
const UNMARKED = new Set(['path', 'circle', 'rect', 'line', 'polyline', 'polygon', 'ellipse', 'g', 'defs', 'linearGradient', 'radialGradient', 'stop', 'use', 'clipPath', 'mask', 'symbol', 'title', 'desc', 'tspan', 'br', 'wbr', 'style', 'script', 'option', 'col'])
const PART = 'virtual:demido-parts'
const RESOLVED = '\0' + PART

type Node = { type: string; start: number; end: number; [k: string]: unknown }

function walk(node: unknown, visit: (n: Node) => void) {
  if (!node || typeof node !== 'object') return
  if (Array.isArray(node)) {
    for (const n of node) walk(n, visit)
    return
  }
  const n = node as Node
  if (typeof n.type === 'string') visit(n)
  for (const k in n) {
    if (k === 'parent') continue
    const v = n[k]
    if (v && typeof v === 'object') walk(v, visit)
  }
}

function files(dir: string, root: string, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) files(p, root, out)
    else if (/\.(tsx?|css)$/.test(name) && !name.endsWith('.d.ts')) out.push(relative(root, p).split(sep).join('/'))
  }
  return out
}

/** A component's name: a capital first, and not all capitals (`MANY`, `ICONS` are lists). */
const componentName = (name: string) => /^[A-Z]/.test(name) && /[a-z]/.test(name)
const MAKERS = new Set(['memo', 'forwardRef', 'lazy'])

function isComponentValue(init: Node | null | undefined): boolean {
  if (!init) return false
  if (init.type === 'ArrowFunctionExpression' || init.type === 'FunctionExpression') return true
  if (init.type === 'CallExpression') {
    const callee = init.callee as Node
    const name = callee.type === 'Identifier' ? (callee.name as string) : callee.type === 'MemberExpression' ? ((callee.property as Node).name as string) : ''
    return MAKERS.has(name)
  }
  return false
}

export function changeable(opts: { root: string; brand: string }): Plugin {
  const web = opts.root
  const runtime = join(web, 'src/app/swap.tsx')
  let ids = new Map<string, number>()
  let list: string[] = []
  /** What a changed file may import by a name that is not a path (packages, Demido's pictures), with the names the
      window itself imports from each (`*`: all of it). Only those: a package is not kept whole for a change that may
      never come, and the window loads nothing more than it did. */
  let parts = new Map<string, Set<string>>()
  /** Demido's files a part loads only when it is needed. */
  let lazyFiles: string[] = []

  const relOf = (id: string) => relative(web, id.split('?')[0]).split(sep).join('/')
  const resolveIn = (from: string, spec: string): string | null => {
    let base: string
    if (spec.startsWith('@/')) base = 'src/' + spec.slice(2)
    else if (spec.startsWith('.')) base = join(dirname(from), spec).split(sep).join('/')
    else return null
    for (const c of [base, `${base}.tsx`, `${base}.ts`, `${base}/index.tsx`, `${base}/index.ts`]) if (ids.has(c) && !c.endsWith('.css')) return c
    return null
  }

  function scan() {
    list = files(join(web, 'src'), web).sort()
    ids = new Map(list.map((p, i) => [p, i]))
    const named = new Map<string, Set<string>>()
    const take = (spec: string, name: string) => {
      if (!named.has(spec)) named.set(spec, new Set())
      named.get(spec)!.add(name)
    }
    const loaded = new Set<string>()
    for (const p of list) {
      if (p.endsWith('.css')) continue
      const r = parseSync(p, readFileSync(join(web, p), 'utf8'), { lang: p.endsWith('.tsx') ? 'tsx' : 'ts', sourceType: 'module' })
      const text = readFileSync(join(web, p), 'utf8')
      const outside = (spec: string) => !spec.endsWith('.css') && !spec.startsWith('.') && !spec.startsWith('@/') && !spec.startsWith('virtual:')
      for (const i of r.module.staticImports) {
        let spec = i.moduleRequest.value
        // A picture or a sound of the window's own (`@/assets/…`): a part too, by its path.
        if (!outside(spec) && !spec.endsWith('.css') && !spec.startsWith('virtual:') && !resolveIn(p, spec)) {
          const base = spec.startsWith('@/') ? 'src/' + spec.slice(2) : join(dirname(p), spec).split(sep).join('/')
          spec = base
        } else if (!outside(spec)) continue
        for (const e of i.entries) {
          if (e.isType) continue
          take(spec, e.importName.kind === 'Name' ? e.importName.name! : e.importName.kind === 'Default' ? 'default' : '*')
        }
      }
      for (const d of r.module.dynamicImports) {
        const m = /^['"`]([^'"`$]+)['"`]$/.exec(text.slice(d.moduleRequest.start, d.moduleRequest.end))
        if (!m) continue
        const local = resolveIn(p, m[1])
        if (local) loaded.add(local)
        else if (outside(m[1])) take(m[1], '*')
      }
    }
    for (const n of ['jsx', 'jsxs', 'Fragment']) take('react/jsx-runtime', n)
    parts = new Map([...named.entries()].sort(([a], [b]) => a.localeCompare(b)))
    lazyFiles = [...loaded].sort()
  }

  function transform(code: string, path: string): string | null {
    const tsx = path.endsWith('.tsx')
    const r = parseSync(path, code, { lang: tsx ? 'tsx' : 'ts', sourceType: 'module' })
    if (r.errors.length) return null
    const edits: [number, number, string][] = []
    const id = ids.get(path)
    // Where each line starts, for the line an element is written on.
    const starts = [0]
    for (let i = 0; i < code.length; i++) if (code.charCodeAt(i) === 10) starts.push(i + 1)
    const lineOf = (at: number) => {
      let lo = 0
      let hi = starts.length - 1
      while (lo < hi) {
        const mid = (lo + hi + 1) >> 1
        if (starts[mid] <= at) lo = mid
        else hi = mid - 1
      }
      return lo + 1
    }
    if (tsx && id !== undefined) {
      walk(r.program, (n) => {
        if (n.type !== 'JSXOpeningElement') return
        const name = n.name as Node
        if (name.type !== 'JSXIdentifier') return
        const tag = name.name as string
        if (!/^[a-z]/.test(tag) || UNMARKED.has(tag)) return
        if ((n.attributes as Node[]).some((a) => a.type === 'JSXAttribute' && (a.name as Node).name === 'data-d')) return
        edits.push([name.end, name.end, ` data-d="${id}:${lineOf(n.start)}"`])
      })
    }
    // Components a .tsx file exports: drawn through a swap point.
    const swapped: string[] = []
    let defaultName: string | null = null
    if (tsx) {
      for (const s of r.program.body as unknown as Node[]) {
        const decl = s.declaration as Node | null | undefined
        if (!decl) continue
        if (s.type === 'ExportNamedDeclaration' && decl.type === 'FunctionDeclaration') {
          const fnId = decl.id as Node | null
          if (!fnId || decl.async || decl.generator || !componentName(fnId.name as string) || decl.declare) continue
          edits.push([s.start, decl.start, ''])
          edits.push([fnId.start, fnId.start + (fnId.name as string).length, `${fnId.name}$demido`])
          swapped.push(fnId.name as string)
        } else if (s.type === 'ExportNamedDeclaration' && decl.type === 'VariableDeclaration' && decl.kind === 'const' && !decl.declare) {
          const ds = decl.declarations as Node[]
          if (!ds.every((d) => (d.id as Node).type === 'Identifier' && componentName((d.id as Node).name as string) && isComponentValue(d.init as Node))) continue
          edits.push([s.start, decl.start, ''])
          for (const d of ds) {
            const vid = d.id as Node
            edits.push([vid.start, vid.start + (vid.name as string).length, `${vid.name}$demido`])
            swapped.push(vid.name as string)
          }
        } else if (s.type === 'ExportDefaultDeclaration' && decl.type === 'FunctionDeclaration') {
          const fnId = decl.id as Node | null
          if (!fnId || decl.async || decl.generator || !componentName(fnId.name as string)) continue
          edits.push([s.start, decl.start, ''])
          edits.push([fnId.start, fnId.start + (fnId.name as string).length, `${fnId.name}$demido`])
          defaultName = fnId.name as string
        }
      }
    }
    edits.sort((a, b) => b[0] - a[0] || b[1] - a[1])
    let out = code
    for (const [from, to, text] of edits) out = out.slice(0, from) + text + out.slice(to)
    const base = path.split('/').pop()!
    const tail: string[] = [
      `import * as __demido_self from ${JSON.stringify('./' + base)};`,
      `import { register as __demido_register, point as __demido_point, draw as __demido_draw } from ${JSON.stringify(runtime)};`,
    ]
    const wrap = (name: string, exported: string) => {
      const key = JSON.stringify(`${path}#${exported}`)
      tail.push(`${exported === 'default' ? 'export default ' : 'export '}function ${name}(props) { return __demido_draw(${key}, props) }`)
      tail.push(`__demido_point(${key}, ${name}$demido, ${name});`)
    }
    for (const name of swapped) wrap(name, name)
    if (defaultName) wrap(defaultName, 'default')
    tail.push(`__demido_register(${JSON.stringify(path)}, __demido_self);`)
    return `${out}\n${tail.join('\n')}\n`
  }

  return {
    name: 'demido-changeable',
    enforce: 'pre',
    buildStart() {
      scan()
    },
    resolveId(spec) {
      if (spec === PART) return RESOLVED
      if (spec.startsWith(`${PART}/`)) return '\0' + spec
      return null
    },
    load(id) {
      // One package's names the window imports, as a module of its own, loaded when a change asks for it.
      if (id.startsWith(`${RESOLVED}/`)) {
        const [key, names] = [...parts.entries()][Number(id.slice(RESOLVED.length + 1))]
        const spec = key.startsWith('src/') ? join(web, key) : key
        if (names.has('*')) return `export * from ${JSON.stringify(spec)};${names.has('default') ? `\nexport { default } from ${JSON.stringify(spec)};` : ''}`
        return `export { ${[...names].map((n) => (n === 'default' ? 'default' : n)).join(', ')} } from ${JSON.stringify(spec)};`
      }
      if (id !== RESOLVED) return null
      const loaders = [
        ...[...parts.keys()].map((p, i) => [p, `${PART}/${i}`] as const),
        ...lazyFiles.map((p) => [p, join(web, p)] as const),
      ]
      return [
        `/* What a changed file may import by name, loaded when it asks (src/app/swap.tsx). */`,
        `export const files = ${JSON.stringify(list)};`,
        `export const parts = {`,
        ...loaders.map(([key, spec]) => `  ${JSON.stringify(key)}: () => import(${JSON.stringify(spec)}),`),
        `};`,
      ].join('\n')
    },
    transform(code, id) {
      if (id.startsWith('\0') || !/\.tsx?$/.test(id.split('?')[0]) || id.includes('/node_modules/')) return null
      const path = relOf(id)
      if (!path.startsWith('src/') || path === 'src/app/swap.tsx' || path.endsWith('.d.ts')) return null
      if (!ids.has(path)) scan()
      const out = transform(code, path)
      return out === null ? null : { code: out, map: null }
    },
    generateBundle() {
      const texts: Record<string, string> = {}
      for (const p of list) texts[p] = readFileSync(join(web, p), 'utf8')
      // Demido's own styles, read by a model to know the names it may use (changed only by adding rules of its own).
      const brand = files(join(opts.brand, 'css'), join(opts.brand, '..'))
      for (const p of brand.filter((x) => x.endsWith('.css'))) texts[p] = readFileSync(join(opts.brand, '..', p), 'utf8')
      const build = createHash('sha256').update(JSON.stringify(texts)).digest('hex').slice(0, 16)
      this.emitFile({
        type: 'asset',
        fileName: 'demido-source.json',
        source: JSON.stringify({ format: 'demido-source/1', build, ids: list, fixed: FIXED, parts: Object.fromEntries([...parts].map(([k, v]) => [k, [...v].sort()])), files: texts }),
      })
    },
  }
}
