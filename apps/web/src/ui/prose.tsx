/* Text written by someone else (a model, a model card), drawn as Markdown and never as HTML. */
import { createContext, memo, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ClipboardEvent, type ReactNode } from 'react'
import { Check, Copy } from 'lucide-react'
import { ContextMenu, Icon } from '@/ui'
import { Chart } from '@/ui/chart'
import { toast } from '@/data/toasts'
import Markdown, { type Components } from 'react-markdown'
import remarkGfm from 'remark-gfm'
import { copyText, writeClipboard } from './clipboard'
import { formulasBack, selectedSource, setApart, type Node } from './formulas'
import type { Drawn } from './formula'

/** A block of code in the language it names, highlighted once the highlighter and the language are loaded;
    until then, and in a language Demido does not know, as it is. Inline code has no language, and is as it is. */
function Code({ className, children }: { className?: string; children?: ReactNode }) {
  const language = /language-([\w+#.-]+)/.exec(className ?? '')?.[1]
  const text = typeof children === 'string' ? children : Array.isArray(children) ? children.join('') : ''
  const [pieces, setPieces] = useState<{ text: string; pieces: [string, string][] } | null>(null)
  useEffect(() => {
    if (!language || !text) return
    let alive = true
    import('./highlight').then((m) => m.highlighted(text, language)).then((found) => { if (alive && found) setPieces({ text, pieces: found }) }, () => {})
    return () => { alive = false }
  }, [language, text])
  if (!language || !pieces || pieces.text !== text) return <code className={className}>{children}</code>
  return <code className={className}>{pieces.pieces.map(([piece, classes], i) => (classes ? <span key={i} className={classes}>{piece}</span> : piece))}</code>
}

/** A block of code with a way to copy it: a button that shows on hover, and the right click. */
function Block({ children }: { children?: ReactNode }) {
  const pre = useRef<HTMLPreElement>(null)
  const [copied, setCopied] = useState(false)
  const language = /language-([\w+#.-]+)/.exec((children as { props?: { className?: string } } | undefined)?.props?.className ?? '')?.[1]
  const copy = () => {
    const text = pre.current?.innerText ?? ''
    writeClipboard(text).then(() => { setCopied(true); setTimeout(() => setCopied(false), 1400) }, () => toast('Not copied.', undefined, 'task-failed'))
  }
  return (
    <ContextMenu items={[{ label: 'Copy the code', lead: <Icon icon={Copy} size="sm" />, onSelect: copy }]}>
      <figure className="d-codeblock">
        <figcaption>
          <span>{language ?? 'code'}</span>
          <button type="button" className="d-button d-button--ghost d-button--sm" onClick={copy} aria-label="Copy the code">
            <Icon icon={copied ? Check : Copy} size="sm" />{copied ? 'Copied' : 'Copy'}
          </button>
        </figcaption>
        <pre ref={pre} className="d-code">{children}</pre>
      </figure>
    </ContextMenu>
  )
}

/** Whether a block of code's fence is closed: one being written has none yet. */
const closed = (block: string) => /\n[ \t>]*(`{3,}|~{3,})[ \t]*$/.test(block)

/** The text being shown, for the parts of it that must know: whether it is still arriving. */
const Shown = createContext({ text: '', writing: false })

/** A block of code, or the chart it is. */
function Pre({ node, children }: { node?: { position?: { start: { offset?: number }; end: { offset?: number } } }; children?: ReactNode }) {
  const { text, writing } = useContext(Shown)
  const block = <Block>{children}</Block>
  const inside = (children as { props?: { className?: string; children?: ReactNode } } | undefined)?.props
  if (!/\blanguage-mermaid\b/i.test(inside?.className ?? '')) return block
  const [from, to] = [node?.position?.start.offset, node?.position?.end.offset]
  if (writing && from !== undefined && to !== undefined && !closed(text.slice(from, to))) return block
  return <Chart source={String(inside?.children ?? '').replace(/\n$/, '')} code={block} />
}

/** A box whose content may be wider than it: it scrolls by itself, and not the conversation around it. While there is more
    than is seen it says so on that side, and the keyboard can go there and move it. */
function Wide({ as: As = 'span', name, className, children }: { as?: 'span' | 'div'; name: string; className: string; children?: ReactNode }) {
  const box = useRef<HTMLDivElement>(null)
  const [more, setMore] = useState('')
  useLayoutEffect(() => {
    const el = box.current!
    const look = () => {
      const [gone, room] = [Math.abs(el.scrollLeft), el.scrollWidth - el.clientWidth]
      setMore(room < 2 ? '' : gone < 2 ? 'after' : gone > room - 2 ? 'before' : 'both')
    }
    look()
    // Of the window it is in: a window taken out of Demido has its own.
    const sized = new (el.ownerDocument.defaultView as typeof globalThis ?? globalThis).ResizeObserver(look)
    sized.observe(el)
    if (el.firstElementChild) sized.observe(el.firstElementChild)
    el.addEventListener('scroll', look, { passive: true })
    return () => { sized.disconnect(); el.removeEventListener('scroll', look) }
  }, [])
  return <As ref={box} className={className} data-more={more || undefined} {...(more && { tabIndex: 0, role: 'region', 'aria-label': name })}>{children}</As>
}

interface Element { type: string; value?: string; tagName?: string; children?: Element[] }
/** How long the words of a cell are, looked at no further than is needed. Chinese, Japanese and Korean letters are twice as wide. */
function lengthOf(node: Element): number {
  let length = node.tagName === 'x-formula' ? 6 : 0
  for (const c of node.value ?? '') length += c >= '\u1100' && /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u.test(c) ? 2 : 1
  for (const child of node.children ?? []) { if (length > 200) break; length += lengthOf(child) }
  return length
}
/** A column is as wide as its cells need, so each says how much that is: a date stays on one line, a sentence gets the
    width of a few words and goes on below. */
const needs = (node?: Element) => {
  const length = node ? lengthOf(node) : 0
  return length <= 12 ? 'line' : length <= 40 ? 'words' : length <= 120 ? 'sentence' : 'text'
}

let drawing: typeof import('./formula') | null = null
/** What draws formulas, once it is loaded. */
function useDrawing() {
  const [is, setIs] = useState(drawing)
  useEffect(() => {
    if (is) return
    let alive = true
    import('./formula').then((m) => { drawing = m; if (alive) setIs(m) }, () => {})
    return () => { alive = false }
  }, [is])
  return is
}
/** A formula, drawn; or as it was written, while it is being written and when it cannot be read. One in a line of words is
    copied by pressing it. It is no stop for the keyboard, as an answer can hold fifty: there, copying the words brings the
    formulas in them along as they were written. */
const Formula = memo(function Formula({ source, tex, display, whole }: { source: string; tex: string; display: string; whole: string }) {
  const m = useDrawing()
  const apart = display === 'yes'
  const { formula, why }: Drawn = m && whole === 'yes' ? m.draw(tex, apart) : {}
  if (!formula) {
    const written = <code title={why && `Not drawn. ${why}`}>{source}</code>
    return apart ? <span className="d-formula d-formula--apart" data-state="written">{written}</span> : written
  }
  if (!apart) {
    const copy = (e: { currentTarget: globalThis.Element }) => { if (e.currentTarget.ownerDocument.getSelection()?.isCollapsed !== false) void copyText(source, 'Formula copied.') }
    return <span className="d-formula" data-formula={source} title={`${source}\nPress to copy`} onClick={copy}>{formula}</span>
  }
  return (
    <ContextMenu items={[{ label: 'Copy the formula', lead: <Icon icon={Copy} size="sm" />, onSelect: () => void copyText(source, 'Formula copied.') }]}>
      <span className="d-formula d-formula--apart" data-formula={source}>
        <Wide name="Formula, wider than its place" className="d-formula__box">{formula}</Wide>
        <button type="button" className="d-button d-button--ghost d-button--sm d-formula__copy" onClick={() => void copyText(source, 'Formula copied.')} aria-label="Copy the formula" title={source}><Icon icon={Copy} size="sm" /></button>
      </span>
    </ContextMenu>
  )
})

/** What is copied of an answer holds its formulas as they were written. */
function copied(e: ClipboardEvent<HTMLElement>) {
  const words = selectedSource(e.currentTarget.ownerDocument.getSelection())
  if (!words) return
  e.preventDefault()
  e.clipboardData.setData('text/plain', words.text)
  if (words.html) e.clipboardData.setData('text/html', words.html)
}

const TONES: Record<string, string> = Object.fromEntries(Object.entries({
  caution: 'warning caution attention', danger: 'danger error failure fail missing bug', good: 'success check done tip hint important', quiet: 'quote cite example abstract summary tldr',
}).flatMap(([tone, kinds]) => kinds.split(' ').map((kind) => [kind, tone])))
/** A quote that begins with `[!tip] A title` is a callout, as Obsidian and GitHub write one: its first line is its kind and
    its title. It looks as it does in the Vault's editor. */
const callouts = () => (tree: Node) => {
  for (const node of tree.children ?? []) {
    callouts()(node)
    const [first, ...others] = node.type === 'blockquote' ? node.children ?? [] : []
    const [start, ...more] = first?.type === 'paragraph' ? first.children ?? [] : []
    const [sign, kind] = (start?.type === 'text' && /^\[!([\w-]+)\][+-]?[ \t]*/.exec(start.value!)) || []
    if (!sign) continue
    const words = [{ ...start, value: start.value!.slice(sign.length) }, ...more]
    const at = words.findIndex((n) => n.type === 'break' || (n.type === 'text' && n.value!.includes('\n')))
    const [line, ...below] = (words[at]?.value ?? '').split('\n')
    const title = at < 0 ? words : [...words.slice(0, at), { type: 'text', value: line }]
    const body = at < 0 ? [] : [{ type: 'text', value: below.join('\n') }, ...words.slice(at + 1)]
    const named = { type: 'emphasis', data: { hName: 'span', hProperties: { className: ['d-callout__kind'] } }, children: [{ type: 'text', value: kind[0].toUpperCase() + kind.slice(1).toLowerCase() }] }
    node.data = { hProperties: { className: ['d-callout'], dataTone: TONES[kind.toLowerCase()] } }
    node.children = [
      { type: 'paragraph', data: { hProperties: { className: ['d-callout__title'] } }, children: [named, { type: 'text', value: ' ' }, ...title] },
      ...(body.length ? [{ type: 'paragraph', children: body }] : []), ...others,
    ]
  }
}

/** What draws each part. The same functions for every drawing: with new ones, React would take everything down and put
    it up again each time the text around it is drawn, and a chart looked at closely would close by itself. */
const PARTS = {
  img: ({ src, alt }) => <span className="d-type-caption d-text-tertiary">[A picture{alt ? ` (${alt})` : ''} that Demido did not load: <code>{typeof src === 'string' ? src : ''}</code>]</span>,
  a: ({ href, children }) => <a href={href} title={href} target="_blank" rel="noreferrer noopener">{children}</a>,
  code: ({ className, children }) => <Code className={className}>{children}</Code>,
  pre: Pre,
  table: ({ children }) => <Wide as="div" name="Table, wider than its place" className="d-table"><table>{children}</table></Wide>,
  th: ({ node, style, children }) => <th style={style} data-needs={needs(node as Element)}>{children}</th>,
  td: ({ node, style, children }) => <td style={style} data-needs={needs(node as Element)}>{children}</td>,
  'x-formula': Formula,
} as Components

/** A model's words, as markdown. Never as HTML: whatever a model writes is text to be shown, not code to be run.

    A picture is never loaded from an address in an answer. A browser fetches a picture by itself, and the
    address can carry text: a file that told a model to end its answer with a picture at
    `…/?d=<what it had read>` would have sent that away with no tool used at all. The address is shown instead.
    A link is only followed when the person presses it, and it opens outside Demido.

    `writing`: the text is still arriving, so a chart whose block is not closed yet is shown as its text, and drawn
    when it is whole. */
export function Prose({ text, writing = false }: { text: string; writing?: boolean }) {
  return <Written text={text} writing={writing} />
}
/** Drawn again only when the words change: reading Markdown is the slowest part of showing a conversation. */
const Written = memo(function Written({ text, writing }: { text: string; writing: boolean }) {
  const { shown, plugins } = useMemo(() => {
    const { text: words, formulas } = setApart(text, writing)
    return { shown: { text: words, writing }, plugins: [remarkGfm, callouts, formulasBack(formulas)] }
  }, [text, writing])
  return (
    <div className="d-prose" onCopy={copied}>
      <Shown.Provider value={shown}>
        <Markdown remarkPlugins={plugins} skipHtml components={PARTS}>{shown.text}</Markdown>
      </Shown.Provider>
    </div>
  )
})
