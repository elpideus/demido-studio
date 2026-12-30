/* The comments under a Telegram channel's post (DECISIONS G39). They live in the channel's discussion group;
   Demido asks Telegram for them each time the panel opens, 50 at a time, and the person comments as themselves,
   to the post or in answer to a comment. */
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { MessageCircle, Reply, SendHorizontal } from 'lucide-react'
import { coreGet } from '@/data/core'
import { draftOf, dropDraft, useDraft } from '@/data/drafts'
import { change, known, useRead } from '@/data/read'
import { toast } from '@/data/toasts'
import { Button, Icon, Signal, Skeleton, Tip } from '@/ui'
import { longTime, stamp } from '@/ui/format'
import { isSend } from '@/ui/keys'
import { linesKey, picksOf, replyOf, wordsOf, written, type Place } from './box'
import { Carried } from './carried'
import { carries, type Line } from './chat'
import { Bar } from './composer'
import { NO_PICKS } from './marks'
import { useNaming } from './naming'
import { apart, putBack, sendOut, useUnsent, waitsFor } from './outbox'
import type { Standing } from './standing'
import { Picture } from './picture'
import { OnItsWay, UnsentNote } from './unsent'
import { Words } from './words'

const enc = encodeURIComponent
const PAGE = 50
const NONE: Line[] = []

export function Comments({ account, post, name, standing, onClose, onOpen }: {
  account: string
  post: Line
  /** The channel's name. */
  name: string
  standing: Standing | null
  /** Escape, with nothing else to leave. */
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
  const [picks, setPicks] = useDraft(picksOf(wordsOf(place)), NO_PICKS)
  const box = useRef<HTMLTextAreaElement>(null)
  const caret = useRef<number | null>(null)
  useLayoutEffect(() => { if (caret.current !== null) box.current?.setSelectionRange(caret.current, caret.current); caret.current = null }, [text])
  // The group its comments are in is not a chat of the person's: those who commented are who can be named.
  const naming = useNaming({
    account, chat: `${post.chat}/${post.id}`, people: true, picks,
    among: useMemo(() => [...new Map((lines ?? NONE).filter((l) => !l.mine && l.from_name && !l.from_id.startsWith('-')).map((l) => [l.from_id, { id: l.from_id, name: l.from_name }])).values()], [lines]),
    onPick: (words, from, pick) => {
      const to = box.current?.selectionStart ?? text.length
      caret.current = from + words.length
      setText((t) => t.slice(0, from) + words + t.slice(to))
      if (pick) setPicks((all) => (all.some((p) => p.at === pick.at) ? all : [...all, pick]))
    },
  }, box)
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
    const { said, picks: named, ...wired } = written('telegram', place)
    if (!wired.text.trim()) return
    const to = draftOf<Line | null>(replyOf(place), null)
    dropDraft(wordsOf(place))
    dropDraft(picksOf(wordsOf(place)))
    dropDraft(replyOf(place))
    sendOut({ ...place, what: 'comment', name, path: url, body: { ...wired, quote: to?.id }, look: { text: wired.text, entities: wired.entities, said, picks: named, media: null, quote: to ? { who: to.mine ? 'You' : to.from_name, text: to.text.slice(0, 80) } : null }, reply: to })
  }
  const byId = new Map((lines ?? []).map((l) => [l.id, l]))

  return (
    <div className="wa__comments scr__fill">
      <div className="wa__comments-all scr__scroll" ref={list}>
        <blockquote className="wa__comments-post"><Words text={post.text || (post.media ? carries(post.media) : '')} entities={post.extra?.entities} service="telegram" /></blockquote>
        {error && <Signal level="caution" actions={<Button size="sm" onClick={() => void again()}>Try again</Button>}>The comments were not read. {error}</Signal>}
        {more && <Button size="sm" variant="ghost" onClick={() => void earlier()}>Show earlier comments</Button>}
        {!lines && !error && <Skeleton rows={4} />}
        {lines?.length === 0 && !onTheirWay.length && <p className="app-empty"><Icon icon={MessageCircle} size="sm" /> No comments yet. Yours is the first.</p>}
        <ul className="wa__comments-list">
          {lines?.map((l) => {
            const quoted = l.quote ? byId.get(l.quote.id) : undefined
            return (
              <li key={l.id} className="wa__comment" data-mine={l.mine ? '' : undefined}>
                <span className="wa__face"><Picture account={account} who={l.from_id} name={l.mine ? 'You' : l.from_name || '?'} size="sm" /></span>
                <span className="wa__who" dir="auto">{l.mine ? 'You' : l.from_name || 'someone'}</span>
                {quoted && <span className="wa__comment-quote">{quoted.mine ? 'You' : quoted.from_name}: {quoted.text.slice(0, 80)}</span>}
                {l.media && <Carried line={l} account={account} service="telegram" onOpen={onOpen} />}
                {l.text && <p className="wa__text" dir="auto"><Words text={l.text} entities={l.extra?.entities} service="telegram" /></p>}
                <span className="wa__comment-meta">
                  <time className="d-text-tertiary" title={longTime(l.at)}>{stamp(l.at)}</time>
                  <Tip label="Answer this comment"><button type="button" className="wa__action" aria-label="Answer this comment" onClick={() => setReplyTo(l)}><Icon icon={Reply} size="sm" /></button></Tip>
                </span>
              </li>
            )
          })}
          {onTheirWay.map((i) => (
            <li key={i.key} className="wa__comment uns" data-mine="" data-state={i.state}>
              <span className="wa__face"><Picture account={account} who={lines?.find((l) => l.mine)?.from_id ?? 'me'} name="You" size="sm" /></span>
              <span className="wa__who">You</span>
              {i.look.quote && <span className="wa__comment-quote">{i.look.quote.who}: {i.look.quote.text}</span>}
              <p className="wa__text"><Words text={i.look.text} entities={i.look.entities} service="telegram" /></p>
              <span className="wa__comment-meta"><span className="d-text-tertiary wa__meta"><OnItsWay item={i} /></span></span>
              <UnsentNote item={i} service="Telegram" standing={standing} waits={Boolean(waitsFor(i, mine))} onEdit={() => void putBack(i.key)} />
            </li>
          ))}
        </ul>
      </div>
      <div className="wa__compose">
        {naming.list}
        {replyTo && <Bar label={`Answering ${replyTo.mine ? 'yourself' : replyTo.from_name}`} text={replyTo.text} onClose={() => setReplyTo(null)} />}
        <form className="wa__box" onSubmit={(e) => { e.preventDefault(); send() }}>
          <textarea ref={box} className="d-composer__input wa__words" rows={1} maxLength={4096} dir="auto" placeholder="Comment, as yourself" aria-label="Comment" value={text} {...naming.aria}
            onChange={(e) => { setText(e.target.value); if (!e.target.value) setPicks(NO_PICKS); naming.look(e) }} onSelect={naming.look}
            onKeyDown={(e) => { if (naming.key(e)) return; if (isSend(e)) { e.preventDefault(); send() } if (e.key === 'Escape' && !e.nativeEvent.isComposing) { e.preventDefault(); if (replyTo) setReplyTo(null); else onClose() } }} />
          <Tip label="Send the comment"><Button variant="primary" size="sm" iconOnly className="wa__send" type="submit" aria-label="Send the comment" disabled={!text.trim()}><Icon icon={SendHorizontal} size="sm" /></Button></Tip>
        </form>
      </div>
    </div>
  )
}
