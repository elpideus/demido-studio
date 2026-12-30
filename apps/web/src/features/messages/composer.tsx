/* The box a message is written in: words with their marks, files that wait, stickers, a voice message; what is answered or
   changed is said over it. The words are kept under the chat they are for (data/drafts.ts) and are read here alone, so
   that typing draws this box again and nothing else. What is sent, and how, is conversation.tsx's. */
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, type ReactNode } from 'react'
import { BarChart3, BellOff, Bold, Check, ChevronDown, Clock, Code, EyeOff, FileText, ImageIcon, Italic, Link2, Mic, Pause, Play, Plus, Quote, SendHorizontal, Smile, SquareCode, Strikethrough, Trash2, Type, Underline, UserRound, X, type LucideIcon } from 'lucide-react'
import { dropDraft, useDraft } from '@/data/drafts'
import { useHolds } from '@/data/holds'
import { toast } from '@/data/toasts'
import { Button, Icon, Menu, Tip, type MenuEntry } from '@/ui'
import { EmojiButton } from '@/ui/emoji'
import { length, shortSize } from '@/ui/format'
import { isSend } from '@/ui/keys'
import { before, changeWaiting, editOf, NO_FILES, picksOf, replyOf, useWaiting, wordsOf, type Place } from './box'
import { Voice } from './carried'
import { carries, type Chat, type Extra, type Line } from './chat'
import { NO_PICKS, pickOf } from './marks'
import { useNaming } from './naming'
import { OwnEmojiContext } from './own-emoji'
import type { Recorder } from './recorder'
import type { Service } from './services'
import { StickerButton, type Chosen } from './stickers'
import { plainWords } from './words'
import './box.css'

/** How each service's marks are written. Telegram's, which go beside the words (marks.ts), as Telegram Desktop writes them. */
interface Mark { label: string; icon: LucideIcon; before: string; after?: string; keys?: string; key?: string; shift?: boolean; /** What is written next is in the mark after the words: an address. */ next?: number }
const MARKS: Record<Service['id'], Mark[]> = {
  whatsapp: [
    { label: 'Bold', icon: Bold, before: '*', keys: 'Ctrl+B', key: 'b' },
    { label: 'Italic', icon: Italic, before: '_', keys: 'Ctrl+I', key: 'i' },
    { label: 'Struck through', icon: Strikethrough, before: '~', keys: 'Ctrl+Shift+X', key: 'x', shift: true },
    { label: 'Code', icon: Code, before: '`', keys: 'Ctrl+E', key: 'e' },
    { label: 'Block of code', icon: SquareCode, before: '```\n', after: '\n```' },
    { label: 'Quote', icon: Quote, before: '> ', after: '' },
  ],
  telegram: [
    { label: 'Bold', icon: Bold, before: '**', keys: 'Ctrl+B', key: 'b' },
    { label: 'Italic', icon: Italic, before: '__', keys: 'Ctrl+I', key: 'i' },
    { label: 'Underlined', icon: Underline, before: '<u>', after: '</u>', keys: 'Ctrl+U', key: 'u' },
    { label: 'Struck through', icon: Strikethrough, before: '~~', keys: 'Ctrl+Shift+X', key: 'x', shift: true },
    { label: 'Hidden until clicked', icon: EyeOff, before: '||', keys: 'Ctrl+Shift+P', key: 'p', shift: true },
    { label: 'Link', icon: Link2, before: '[', after: '](https://)', keys: 'Ctrl+K', key: 'k', next: 10 },
    { label: 'Code', icon: Code, before: '`', keys: 'Ctrl+E', key: 'e' },
    { label: 'Block of code', icon: SquareCode, before: '```\n', after: '\n```' },
    { label: 'Quote', icon: Quote, before: '> ', after: '' },
  ],
  discord: [
    { label: 'Bold', icon: Bold, before: '**', keys: 'Ctrl+B', key: 'b' },
    { label: 'Italic', icon: Italic, before: '*', keys: 'Ctrl+I', key: 'i' },
    { label: 'Underlined', icon: Underline, before: '__', keys: 'Ctrl+U', key: 'u' },
    { label: 'Struck through', icon: Strikethrough, before: '~~', keys: 'Ctrl+Shift+X', key: 'x', shift: true },
    { label: 'Hidden until clicked', icon: EyeOff, before: '||' },
    { label: 'Code', icon: Code, before: '`', keys: 'Ctrl+E', key: 'e' },
    { label: 'Block of code', icon: SquareCode, before: '```\n', after: '\n```' },
    { label: 'Quote', icon: Quote, before: '> ', after: '' },
  ],
}
const LONGEST: Record<Service['id'], number> = { whatsapp: 65536, telegram: 4096, discord: 2000 }

export interface ComposerDoes {
  send: (voice?: Awaited<ReturnType<Recorder['stop']>>, silent?: boolean) => void
  sendChosen: (c: Chosen) => void
  /** A press on a bot's keyboard. */
  sendWords: (words: string) => void
  attach: (files: FileList | File[] | null) => void
  tellTyping: (state: 'typing' | 'recording' | 'paused') => void
  edit: (l: Line | null) => void
  /** The person's newest message, if it can still be changed. */
  editNewest: () => boolean
  poll: () => void
  contact: () => void
  later: () => void
}

export function Composer({ svc, chat, place, editing, saving, hint, keyboard, words: wordsOnly, secret, channels, recorder, nameFor, does }: {
  svc: Service
  chat: Chat
  place: Place
  editing: Line | null
  saving: boolean
  /** What the empty box says. */
  hint: string
  keyboard: Extra['keyboard'] | null
  /** Demido posts words only to a WhatsApp channel (G38). */
  words: boolean
  secret: boolean
  /** Those of its Discord server, to be named with "#". */
  channels?: Chat[]
  recorder: Recorder
  nameFor: (id?: string | null) => string
  does: ComposerDoes
}) {
  const full = svc.id !== 'discord', telegram = svc.id === 'telegram'
  const its = editing ? editOf(place, editing.id) : wordsOf(place), was = editing ? before(svc.id, editing, nameFor) : null
  const [text, setText] = useDraft(its, was?.text ?? '')
  const [picks, setPicks] = useDraft(picksOf(its), was?.picks ?? NO_PICKS)
  const [replyTo, setReplyTo] = useDraft<Line | null>(replyOf(place), null)
  const pending = useWaiting((s) => s[wordsOf(place)]) ?? NO_FILES
  useHolds(() => (recorder.recording ? 'recording' : pending.length ? 'files' : null))
  const box = useRef<HTMLTextAreaElement>(null)
  const files = useRef<HTMLInputElement>(null)
  const marks = MARKS[svc.id]
  const own = useContext(OwnEmojiContext)
  /** Where the caret goes once the words are drawn. */
  const caret = useRef<[number, number] | null>(null)
  const naming = useNaming({
    account: place.account, chat: place.chat, topic: place.topic, people: chat.kind !== 'direct' && !secret && !wordsOnly, byUsername: telegram, channels, emoji: useMemo(() => own.flatMap((s) => s.emoji), [own]), picks,
    onPick: (words, from, pick) => {
      const to = box.current?.selectionStart ?? text.length
      caret.current = [from + words.length, from + words.length]
      setText((t) => t.slice(0, from) + words + t.slice(to))
      if (pick) setPicks((all) => (all.some((p) => p.at === pick.at) ? all : [...all, pick]))
    },
  }, box)
  useLayoutEffect(() => {
    if (!caret.current || !box.current) return
    box.current.setSelectionRange(...caret.current)
    caret.current = null
  }, [text])
  // A chat that is opened, a message that is answered or changed: the next thing is to write.
  const at = `${wordsOf(place)} ${editing?.id ?? ''} ${replyTo?.id ?? ''}`
  useEffect(() => { box.current?.focus({ preventScroll: true }) }, [at])
  // So it is after a recording was sent or thrown away, unless the person is somewhere else by then.
  useEffect(() => {
    const page = box.current?.ownerDocument
    if (page && !recorder.recording && page.activeElement === page.body) box.current!.focus({ preventScroll: true })
  }, [recorder.recording])

  const put = (words: string) => {
    const el = box.current
    const [from, to] = el ? [el.selectionStart, el.selectionEnd] : [text.length, text.length]
    caret.current = [from + words.length, from + words.length]
    setText((t) => t.slice(0, from) + words + t.slice(to))
  }
  /** Puts a mark around what is chosen, or takes it away; with nothing chosen, the caret stands between the two. */
  const mark = (m: Mark) => {
    const el = box.current
    if (!el) return
    const start = m.before, after = m.after ?? m.before
    const from = m.after === '' ? text.lastIndexOf('\n', el.selectionStart - 1) + 1 : el.selectionStart
    const to = el.selectionEnd
    const chosen = text.slice(from, to)
    const has = text.slice(from - start.length, from) === start && after !== '' && text.slice(to, to + after.length) === after
    const next = has ? text.slice(0, from - start.length) + chosen + text.slice(to + after.length) : text.slice(0, from) + start + chosen + after + text.slice(to)
    const by = has ? -start.length : start.length
    // A link's words are there already: its address is what is missing.
    caret.current = m.next && !has && chosen ? [to + by + 2, to + by + m.next] : [from + by, to + by]
    setText(next.slice(0, LONGEST[svc.id]))
    el.focus()
  }
  const choose = (accept: string) => { if (files.current) { files.current.accept = accept; files.current.click() } }
  const more: MenuEntry[] = [
    // Demido posts words to a WhatsApp channel; files, polls and voice there are not built (G38).
    ...(!wordsOnly ? [
      { label: 'Photos and videos', lead: <Icon icon={ImageIcon} size="sm" />, onSelect: () => choose('image/*,video/*') },
      { label: 'Document', lead: <Icon icon={FileText} size="sm" />, onSelect: () => choose('') },
    ] : []),
    ...(!secret && !wordsOnly ? [{ label: 'Poll', lead: <Icon icon={BarChart3} size="sm" />, onSelect: does.poll }] : []),
    ...(!secret && !wordsOnly && svc.id !== 'discord' ? [{ label: 'Contact', lead: <Icon icon={UserRound} size="sm" />, onSelect: does.contact }] : []),
    ...(!secret ? [{ kind: 'more' as const, label: 'Formatting', lead: <Icon icon={Type} size="sm" />, items: marks.map((m) => ({ label: m.label, hint: m.keys, lead: <Icon icon={m.icon} size="sm" />, onSelect: () => mark(m) })) }] : []),
  ]
  const empty = !text.trim() && !pending.length
  const over = editing ?? replyTo

  return (
    <div className="wa__compose">
      {!recorder.recording && naming.list}
      {over && (
        <Bar label={editing ? 'Editing your message' : `Answering ${over.mine ? 'yourself' : over.from_name || nameFor(over.from_id)}`} text={plainWords(over.text, svc.id, nameFor) || (over.media ? carries(over.media) : '')}
          onClose={() => { if (editing) { dropDraft(its); dropDraft(picksOf(its)); does.edit(null) } else setReplyTo(null) }} />
      )}
      {pending.length > 0 && (
        <div className="wa__attached" aria-label="Files to send">
          {pending.map((p, i) => (
            <div key={i} className="wa__chip">
              {p.kind === 'image' && p.preview ? <img src={p.preview} alt="" /> : p.kind === 'video' && p.thumb ? <img src={`data:image/jpeg;base64,${p.thumb}`} alt="" /> : <span className="wa__chip-icon"><Icon icon={p.kind === 'video' ? Play : p.kind === 'voice' ? Mic : FileText} size="sm" /></span>}
              <span className="wa__chip-text"><span dir="auto" title={p.file.name}>{p.file.name}</span><span className="d-text-tertiary">{(p.kind === 'video' || p.kind === 'voice') && p.seconds ? length(p.seconds) : shortSize(p.file.size)}</span></span>
              <button type="button" className="wa__chip-x" aria-label={`Do not send ${p.file.name}`} onClick={() => { if (p.preview) URL.revokeObjectURL(p.preview); changeWaiting(wordsOf(place), (all) => all.filter((x) => x !== p)) }}><Icon icon={X} size="sm" /></button>
            </div>
          ))}
        </div>
      )}
      {keyboard?.rows && (
        <div className="wa__keyboard" aria-label="The bot's keyboard">
          {keyboard.rows.map((row, r) => <div key={r} className="wa__buttons-row">{row.map((b, k) => <button key={k} type="button" className="wa__button" onClick={() => does.sendWords(b.text)}>{b.text}</button>)}</div>)}
        </div>
      )}
      {recorder.recording ? (
        <div className="wa__box wa__recording">
          <Tip label="Throw it away"><Button size="sm" variant="ghost" iconOnly aria-label="Throw the recording away" onClick={() => { void recorder.stop(false); does.tellTyping('paused') }}><Icon icon={Trash2} /></Button></Tip>
          {!recorder.cut && !recorder.held && <span className="wa__rec-dot" />}
          {(recorder.cut || !recorder.heard) && <span className="wa__rec-time" role="timer">{length(recorder.seconds)}</span>}
          {recorder.cut ? <span className="wa__rec-cut" role="status">The microphone went away. This much was recorded.</span>
            : recorder.heard ? <Voice key={recorder.heard.src} src={recorder.heard.src} seconds={recorder.seconds} waveform={recorder.heard.waveform} mine />
            : <span className="wa__rec-levels" aria-hidden="true">{recorder.levels.map((v, i) => <span key={i} style={{ scale: `1 ${Math.max(0.08, v / 100)}` }} />)}</span>}
          {!recorder.cut && <Tip label={recorder.held ? 'Go on recording' : 'Pause it, to listen to it or go on later'}><Button size="sm" variant="ghost" iconOnly aria-label={recorder.held ? 'Go on recording' : 'Pause the recording'} onClick={() => { if (recorder.held) recorder.goOn(); else void recorder.hold(); does.tellTyping(recorder.held ? 'recording' : 'paused') }}><Icon icon={recorder.held ? Mic : Pause} /></Button></Tip>}
          <Button variant="primary" size="sm" iconOnly className="wa__send" aria-label="Send the voice message" onClick={() => void recorder.stop(true).then((p) => { does.tellTyping('paused'); if (p) does.send(p) })}><Icon icon={SendHorizontal} size="sm" /></Button>
        </div>
      ) : (
        <form className="wa__box" onSubmit={(e) => { e.preventDefault(); does.send() }}>
          <input ref={files} type="file" multiple hidden onChange={(e) => { does.attach(e.target.files && [...e.target.files]); e.target.value = '' }} />
          {more.length > 0 && !editing && <Menu side="top" trigger={<Button size="sm" variant="ghost" iconOnly aria-label="Attach"><Icon icon={Plus} /></Button>} items={more} />}
          <EmojiButton trigger={<Icon icon={Smile} />} onPick={put} />
          {!wordsOnly && !secret && !editing && <StickerButton account={place.account} service={svc.id} own={own} onPick={does.sendChosen}
            onOwn={(e) => { const pick = pickOf(picks, ':', e.name, { id: e.id, kind: 'emoji', ...(e.moving ? { moving: true } : {}) }); setPicks((all) => (all.some((p) => p.at === pick.at) ? all : [...all, pick])); put(`${pick.at} `) }} />}
          <textarea ref={box} className="d-composer__input wa__words" rows={1} maxLength={LONGEST[svc.id]} placeholder={pending.length ? 'Add a caption' : hint} aria-label="Message" dir="auto" value={text} {...naming.aria}
            onChange={(e) => { setText(e.target.value); if (e.target.value) does.tellTyping('typing'); else setPicks(NO_PICKS); naming.look(e) }}
            onSelect={naming.look}
            onPaste={(e) => { if (e.clipboardData.files.length) { e.preventDefault(); does.attach([...e.clipboardData.files]) } }}
            onKeyDown={(e) => {
              if (naming.key(e)) return
              if (isSend(e)) { e.preventDefault(); does.send(); return }
              if (e.nativeEvent.isComposing) return
              // Escape leaves the change or the answer; the words stay, to go on with.
              if (e.key === 'Escape' && (editing || replyTo)) { e.preventDefault(); if (editing) does.edit(null); else setReplyTo(null); return }
              if (e.key === 'ArrowUp' && !text && !editing && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) { if (does.editNewest()) e.preventDefault(); return }
              const m = (e.ctrlKey || e.metaKey) && !e.altKey && !secret ? marks.find((x) => x.key === e.key.toLowerCase() && Boolean(x.shift) === e.shiftKey) : undefined
              if (m) { e.preventDefault(); mark(m) }
            }} />
          {empty && !editing && !wordsOnly ? (
            <Tip label="Record a voice message"><Button variant="ghost" size="sm" iconOnly aria-label="Record a voice message" onClick={() => void recorder.start().then((on) => { if (on) does.tellTyping('recording') }, (e: Error) => toast(`The microphone could not be used. ${e.message}`, undefined, 'task-failed'))}><Icon icon={Mic} /></Button></Tip>
          ) : (
            <>
              {full && !editing && !secret && <Menu side="top" align="end" trigger={<Button size="sm" variant="ghost" iconOnly className="wa__how" aria-label="Send options" disabled={empty}><Icon icon={ChevronDown} size="sm" /></Button>} items={[
                { label: 'Send later…', lead: <Icon icon={Clock} size="sm" />, onSelect: does.later },
                ...(telegram ? [{ label: 'Send without sound', lead: <Icon icon={BellOff} size="sm" />, onSelect: () => does.send(null, true) }] : []),
              ]} />}
              {editing
                ? <Button variant="primary" size="sm" type="submit" disabled={saving || !text.trim()}><Icon icon={Check} size="sm" />{saving ? 'Saving…' : 'Save'}</Button>
                : <Tip label="Send"><Button variant="primary" size="sm" iconOnly className="wa__send" type="submit" aria-label="Send" disabled={saving || empty}><Icon icon={SendHorizontal} size="sm" /></Button></Tip>}
            </>
          )}
        </form>
      )}
    </div>
  )
}

/** Over the box: what is answered, or changed. */
export function Bar({ label, text, onClose }: { label: ReactNode; text: ReactNode; onClose: () => void }) {
  return (
    <div className="wa__replying">
      <div className="wa__quote"><strong dir="auto">{label}</strong><span dir="auto">{text}</span></div>
      <Button size="sm" variant="ghost" iconOnly aria-label="Cancel" onClick={onClose}><Icon icon={X} size="sm" /></Button>
    </div>
  )
}
