/* The comments under a Telegram channel's post (DECISIONS G39). They live in the channel's discussion group;
   Demido asks Telegram for them each time the panel opens, 50 at a time, and the person comments as themselves,
   to the post or in answer to a comment. */
import { useEffect, useMemo, useRef, useState } from 'react'
import { MessageCircle, Reply, SendHorizontal, X } from 'lucide-react'
import { coreGet } from '@/data/core'
import { draftOf, dropDraft, useDraft } from '@/data/drafts'
import { change, known, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Icon, Signal, Tip } from '@/ui'
import { isSend } from '@/ui/keys'
import { linesKey, replyOf, wordsOf, type Place } from './box'
import { Carried } from './carried'
import { apart, putBack, sendOut, useUnsent, waitsFor } from './outbox'
import type { Standing } from './standing'
import { OnItsWay, UnsentNote } from './unsent'
import { Words } from './words'
import type { Line } from './conversation'

const enc = encodeURIComponent
const PAGE = 50
const NONE: Line[] = []

export function Comments({ account, post, name, standing, onClose, onOpen }: {
  account: string
  post: Line
  /** The channel's name. */
  name: string
  standing: Standing | null
  onClose: () => void
  onOpen: (src: string, kind: 'image' | 'video') => void
}) {
  const url = `/linked/${enc(account)}/chats/${enc(post.chat)}/messages/${enc(post.id)}/comments`
  const place: Place = { account, chat: post.chat, topic: null, post: post.id }
  const key = linesKey(place)
  const [first, setFirst] = useState<string | null>(null)
  const { data: lines, error, again } = useRead<Line[]>(key, () => coreGet<Line[]>(url).then((now) => {
    if (now.length < PAGE) setFirst(now[0]?.id ?? '')
    // Those asked for earlier stay above the newest, as long as the two meet.
    const was = known<Line[]>(key) ?? NONE
    const at = was.findIndex((l) => l.id === now[0]?.id)
    return at < 0 ? now : [...was.slice(0, at), ...now]
  }))
  const more = Boolean(lines && lines.length >= PAGE && lines[0].id !== first)
  // What is typed is kept under the post it is for, and so is the comment it answers.
  const [text, setText] = useDraft(wordsOf(place), '')
  const [replyTo, setReplyTo] = useDraft<Line | null>(replyOf(place), null)
  const outbox = useUnsent()
  const mine = useMemo(() => Object.values(outbox).filter((i) => i.what === 'comment' && i.account === account && i.chat === post.chat && i.post === post.id).sort((a, b) => a.at - b.at), [outbox, account, post.chat, post.id])
  const onTheirWay = apart(mine, lines ?? NONE)
  const list = useRef<HTMLDivElement>(null)
  // The connection is back: what could not be read without it is.
  useEffect(() => { if (!standing && error) void again() }, [!standing])
  // Opened at the newest; and one that is sent, or did not go, is in view.
  const tail = onTheirWay.map((i) => `${i.key}${i.state}`).join()
  useEffect(() => { list.current?.scrollTo({ top: list.current.scrollHeight }) }, [key, lines === undefined, tail])

  const earlier = async () => {
    if (!lines?.length) return
    try {
      const got = await coreGet<Line[]>(`${url}?before=${enc(lines[0].id)}`)
      change<Line[]>(key, (was) => was && [...got.filter((g) => !was.some((x) => x.id === g.id)), ...was])
      if (got.length < PAGE) setFirst(got[0]?.id ?? lines[0].id)
    } catch (e) { toast(`Not read. ${(e as Error).message}`, undefined, 'task-failed') }
  }
  const send = () => {
    // As it is this moment: a second press finds an empty box.
    const words = draftOf(wordsOf(place), '').trim()
    if (!words) return
    const to = draftOf<Line | null>(replyOf(place), null)
    dropDraft(wordsOf(place))
    dropDraft(replyOf(place))
    sendOut({ ...place, what: 'comment', name, path: url, body: { text: words, quote: to?.id }, look: { text: words, media: null, quote: to ? { who: to.mine ? 'You' : to.from_name, text: to.text.slice(0, 80) } : null }, reply: to })
  }
  const byId = new Map((lines ?? []).map((l) => [l.id, l]))
  const time = (at: number) => new Date(at).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })

  return (
    <aside className="wa__details wa__comments" aria-label="Comments">
      <div className="app-side__head"><span className="d-type-headline">Comments</span><Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={onClose}><Icon icon={X} /></Button></div>
      <div className="wa__details-scroll" ref={list}>
        <blockquote className="wa__comments-post"><Words text={post.text || (post.media ? `[${post.media.kind}]` : '')} entities={post.extra?.entities} service="telegram" /></blockquote>
        {error && <Signal level="caution" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>The comments were not read. {error}</Signal>}
        {more && <Button size="sm" variant="ghost" onClick={() => void earlier()}>Show earlier comments</Button>}
        {!lines && !error && <p className="app-empty">Reading the comments…</p>}
        {lines?.length === 0 && !onTheirWay.length && <p className="app-empty"><Icon icon={MessageCircle} /> No comments yet.</p>}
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
          {onTheirWay.map((i) => (
            <li key={i.key} className="wa__comment uns" data-mine="" data-state={i.state}>
              <span className="wa__who">You</span>
              {i.look.quote && <span className="wa__comment-quote">{i.look.quote.who}: {i.look.quote.text}</span>}
              <p className="wa__text"><Words text={i.look.text} service="telegram" /></p>
              <span className="wa__comment-meta"><span className="d-text-tertiary wa__meta"><OnItsWay item={i} /></span></span>
              <UnsentNote item={i} service="Telegram" standing={standing} waits={Boolean(waitsFor(i, mine))} onEdit={() => void putBack(i.key)} />
            </li>
          ))}
        </ul>
      </div>
      <div className="wa__compose">
        {replyTo && (
          <div className="wa__replying">
            <div className="wa__quote"><strong>{replyTo.mine ? 'You' : replyTo.from_name}</strong><span>{replyTo.text}</span></div>
            <Button size="sm" variant="ghost" iconOnly aria-label="Cancel" onClick={() => setReplyTo(null)}><Icon icon={X} /></Button>
          </div>
        )}
        <form className="d-composer chat__composer" onSubmit={(e) => { e.preventDefault(); send() }}>
          <textarea className="d-composer__input" rows={1} maxLength={4096} placeholder="Comment, as yourself" aria-label="Comment" value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => { if (isSend(e)) { e.preventDefault(); send() } if (e.key === 'Escape' && replyTo) { e.preventDefault(); setReplyTo(null) } }} />
          <div className="d-composer__bar">
            <span className="d-composer__spacer" />
            <Button variant="primary" size="sm" type="submit" disabled={!text.trim()}><Icon icon={SendHorizontal} size="sm" />Comment</Button>
          </div>
        </form>
      </div>
    </aside>
  )
}
