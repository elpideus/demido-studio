/* Text written by someone else (a model, a model card), drawn as Markdown and never as HTML. */
import { createContext, memo, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { Check, Copy } from 'lucide-react'
import { ContextMenu, Icon } from '@/ui'
import { Chart } from '@/ui/chart'
import { toast } from '@/data/toasts'
import Markdown, { type Components } from 'react-markdown'
import remarkGfm from 'remark-gfm'
import { writeClipboard } from './clipboard'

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

/** What draws each part. The same functions for every drawing: with new ones, React would take everything down and put
    it up again each time the text around it is drawn, and a chart looked at closely would close by itself. */
const PARTS: Components = {
  img: ({ src, alt }) => <span className="d-type-caption d-text-tertiary">[A picture{alt ? ` (${alt})` : ''} that Demido did not load: <code>{typeof src === 'string' ? src : ''}</code>]</span>,
  a: ({ href, children }) => <a href={href} title={href} target="_blank" rel="noreferrer noopener">{children}</a>,
  code: ({ className, children }) => <Code className={className}>{children}</Code>,
  pre: Pre,
}
const PLUGINS = [remarkGfm]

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
  const shown = useMemo(() => ({ text, writing }), [text, writing])
  return (
    <div className="d-prose">
      <Shown.Provider value={shown}>
        <Markdown remarkPlugins={PLUGINS} skipHtml components={PARTS}>{text}</Markdown>
      </Shown.Provider>
    </div>
  )
})
