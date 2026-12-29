/* The comments under a Telegram channel's post (DECISIONS G39). They live in the channel's discussion group;
   Demido asks Telegram for them each time the panel opens, 50 at a time, and the person comments as themselves,
   to the post or in answer to a comment. */
import { useEffect, useRef, useState } from 'react'
import { MessageCircle, Reply, SendHorizontal, X } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { back, draftOf, dropDraft, setDraft, useDraft } from '@/data/drafts'
import { toast } from '@/data/store'
import { Button, Icon, Tip } from '@/ui'
import { isSend } from '@/ui/keys'
import { Carried } from './carried'
import { Words } from './words'
import type { Line } from './conversation'

const enc = encodeURIComponent

export function Comments({ account, post, onClose, onOpen, onCommented }: {
  account: string
  post: Line
  onClose: () => void
  onOpen: (src: string, kind: 'image' | 'video') => void
  onCommented: () => void
}) {
  const url = `/linked/${enc(account)}/chats/${enc(post.chat)}/messages/${enc(post.id)}/comments`
  const [lines, setLines] = useState<Line[] | null>(null)
  const [more, setMore] = useState(false)
  // What is typed is kept under the post it is for, and an answer is shown under the post it was asked for.
  const place = `comment/${account}/${post.chat}/${post.id}`
  const [text, setText] = useDraft(place, '')
  const shown = useRef(url)
  shown.current = url
  const on = useRef(false)
  const [replyTo, setReplyTo] = useState<Line | null>(null)
  const [busy, setBusy] = useState(false)
  const list = useRef<HTMLDivElement>(null)

  useEffect(() => {
    let alive = true
    setLines(null); setReplyTo(null); setMore(false)
    void coreGet<Line[]>(url).then((l) => { if (!alive) return; setLines(l); setMore(l.length >= 50); requestAnimationFrame(() => list.current?.scrollTo({ top: list.current.scrollHeight })) }, (e: Error) => { if (!alive) return; toast(`The comments were not read. ${e.message}`, undefined, 'task-failed'); setLines([]) })
    return () => { alive = false }
  }, [url])

  const earlier = async () => {
    if (!lines?.length) return
    try {
      const got = await coreGet<Line[]>(`${url}?before=${enc(lines[0].id)}`)
      if (shown.current !== url) return
      setLines((l) => [...got.filter((g) => !l?.some((x) => x.id === g.id)), ...(l ?? [])])
      setMore(got.length >= 50)
    } catch (e) { toast(`Not read. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const send = async () => {
    const words = draftOf(place, '').trim()
    if (!words || on.current) return
    on.current = true
    dropDraft(place)
    setBusy(true)
    try {
      const l = await coreSend<Line>('POST', url, { text: words, quote: replyTo?.id })
      onCommented()
      if (shown.current === url) {
        setLines((all) => [...(all ?? []), l])
        setReplyTo(null)
        list.current?.ownerDocument.defaultView?.requestAnimationFrame(() => list.current?.scrollTo({ top: list.current.scrollHeight, behavior: 'smooth' }))
      }
    } catch (e) {
      setDraft(place, '', (since) => back(words, since))
      toast(`Not sent. ${(e as Error).message}`, undefined, 'task-failed')
    }
    on.current = false
    setBusy(false)
  }
  const byId = new Map((lines ?? []).map((l) => [l.id, l]))
  const time = (at: number) => new Date(at).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })

  return (
    <aside className="wa__details wa__comments" aria-label="Comments">
      <div className="app-side__head"><span className="d-type-headline">Comments</span><Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} /></Button></div>
      <div className="wa__details-scroll" ref={list}>
        <blockquote className="wa__comments-post"><Words text={post.text || (post.media ? `[${post.media.kind}]` : '')} entities={post.extra?.entities} service="telegram" /></blockquote>
        {more && <Button size="sm" variant="ghost" onClick={() => void earlier()}>Show earlier comments</Button>}
        {lines === null && <p className="app-empty">Reading the comments…</p>}
        {lines?.length === 0 && <p className="app-empty"><Icon icon={MessageCircle} /> No comments yet.</p>}
        <ul className="wa__comments-list">
          {lines?.map((l) => {
            const quoted = l.quote ? byId.get(l.quote.id) : undefined
            return (
              <li key={l.id} className="wa__comment" data-mine={l.mine ? '' : undefined}>
                <span className="wa__who">{l.mine ? 'You' : l.from_name || 'someone'}</span>
                {quoted && <span className="wa__comment-quote">{quoted.mine ? 'You' : quoted.from_name}: {quoted.text.slice(0, 80)}</span>}
                {l.media && <Carried line={l} account={account} service="telegram" onOpen={onOpen} />}
                {l.text && <p className="wa__text"><Words text={l.text} entities={l.extra?.entities} service="telegram" /></p>}
                <span className="wa__comment-meta">
                  <span className="d-text-tertiary">{time(l.at)}</span>
                  <Tip label="Answer this comment"><button type="button" className="wa__action" aria-label="Answer this comment" onClick={() => setReplyTo(l)}><Icon icon={Reply} size="sm" /></button></Tip>
                </span>
              </li>
            )
          })}
        </ul>
      </div>
      <div className="wa__compose">
        {replyTo && (
          <div className="wa__replying">
            <div className="wa__quote"><strong>{replyTo.mine ? 'You' : replyTo.from_name}</strong><span>{replyTo.text}</span></div>
            <Button size="sm" variant="ghost" iconOnly aria-label="Cancel" onClick={() => setReplyTo(null)}><Icon icon={X} /></Button>
          </div>
        )}
        <form className="d-composer chat__composer" onSubmit={(e) => { e.preventDefault(); void send() }}>
          <textarea className="d-composer__input" rows={1} maxLength={4096} placeholder="Comment, as yourself" aria-label="Comment" value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); void send() } if (e.key === 'Escape' && replyTo) { e.preventDefault(); setReplyTo(null) } }} />
          <div className="d-composer__bar">
            <span className="d-composer__spacer" />
            <Button variant="primary" size="sm" type="submit" disabled={busy || !text.trim()}><Icon icon={SendHorizontal} size="sm" />{busy ? 'Sending…' : 'Comment'}</Button>
          </div>
        </form>
      </div>
    </aside>
  )
}
