/* The page itself: drawn as Demido's browser draws it, and used with the mouse, the keys and a finger. Over it, only what
   the person has to know or decide now: who has the browser, a file or a site the page asks for, why it did not open. */
import { useEffect, useRef, useState, type ClipboardEvent, type DragEvent, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode, type WheelEvent } from 'react'
import { AppWindow, ArrowLeft, ArrowRight, ChevronDown, ChevronUp, ClipboardPaste, Copy, Download, ExternalLink, FileUp, Globe, Hand, Image as ImageIcon, KeyRound, Link, RotateCw, Search, ShieldQuestion, TextSelect, Unplug, X } from 'lucide-react'
import { coreGet, coreSend } from '@/data/core'
import { nameOf, useBrowser } from '@/data/browser'
import { toast } from '@/data/toasts'
import { flat } from '@/features/sessions/said'
import { Button, Empty, Glyph, Icon, MenuAt, type MenuEntry } from '@/ui'
import { copyText } from '@/ui/clipboard'
import { isDesktops } from '@/ui/keys'
import { shortSize } from '@/ui/format'
import { BoxOver } from './box'
import type { Live, Point, There } from './live'
import { MarksDrawn, MarksTools, useMarks } from './marks'
import { NoSound } from './sound'
import { blank, doing, host, whyNot } from './words'

const bits = (e: { altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }) => (e.altKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.metaKey ? 4 : 0) | (e.shiftKey ? 8 : 0)

/** `press`: takes the keys that are the browser's own before the page has them. `profile`: the sign-ins it uses. `start`: what
    stands in a tab with no page yet. */
export function Stage({ live, press, profile, start }: { live: Live; press: (e: KeyboardEvent) => boolean; profile: string | null; start: ReactNode }) {
  const { send, at, tab, state, turn, own } = live
  const marks = useMarks(live)
  const using = marks.tool === 'browse'
  const pressedAt = useRef({ x: 0, y: 0 })
  const moving = useRef(false)
  const fingers = useRef(new Map<number, Point>())
  const empty = state === 'open' && !live.failed && !live.loading && (!tab || blank(tab.address))

  const mouse = (event: string, e: MouseEvent | WheelEvent, more: object = {}) => {
    const [x, y] = at(e)
    send({ type: 'mouse', event, x, y, button: ['left', 'middle', 'right'][e.button] ?? 'none', buttons: e.buttons, clickCount: e.detail || 1, modifiers: bits(e), ...more })
  }
  const down = (e: MouseEvent) => {
    // The keys go into the box for them, and the press does not take them from it.
    e.preventDefault()
    live.toPage()
    if (using) mouse('mousePressed', e)
    else marks.down(at(e))
  }
  const move = (e: MouseEvent) => {
    if (!using) return marks.move(at(e))
    if (moving.current) return
    moving.current = true
    requestAnimationFrame(() => { moving.current = false; mouse('mouseMoved', e, { button: e.buttons ? 'left' : 'none' }) })
  }
  const up = (e: MouseEvent) => {
    if (e.button === 2) pressedAt.current = { x: e.clientX, y: e.clientY }
    if (!using) return void marks.up(at(e))
    // Where the pointer let go, as a move first: a quick drag can end before its last move went (they go a frame at a
    // time), and a selection reaches only as far as the page heard the pointer go.
    if (e.button === 0) mouse('mouseMoved', e, { button: 'left', buttons: 1 })
    mouse('mouseReleased', e)
  }
  /** A finger on the page: its touches, as a phone's. Mouse pointers go as the mouse. */
  const touch = (e: PointerEvent) => {
    if (e.pointerType !== 'touch' || !using) return
    const starts = e.type === 'pointerdown', moves = e.type === 'pointermove'
    if (moves && !fingers.current.has(e.pointerId)) return
    e.preventDefault()
    if (starts || moves) fingers.current.set(e.pointerId, at(e))
    else fingers.current.delete(e.pointerId)
    // A finger lifted while others stay is a move of those that stay.
    const event = starts ? 'touchStart' : moves || fingers.current.size ? 'touchMove' : e.type === 'pointercancel' ? 'touchCancel' : 'touchEnd'
    send({ type: 'touch', event, points: [...fingers.current].map(([id, [x, y]]) => ({ id, x, y })) })
  }
  const key = (e: KeyboardEvent, up = false) => {
    // Words an input method is putting together: the box below hears them, and they go as they are written.
    if (e.nativeEvent.isComposing || e.keyCode === 229) return
    // F6 leaves the page for the next column, as everywhere in Demido.
    if (e.key === 'F6' || isDesktops(e)) return
    if (!up && press(e)) return e.preventDefault()
    if (!using) return
    const k = e.key.toLowerCase(), command = e.ctrlKey || e.metaKey
    // Pasting goes as the paste itself, and copying brings back what was copied.
    if (command && !e.altKey && k === 'v') return
    e.preventDefault()
    if (command && !e.altKey && !e.shiftKey && (k === 'c' || k === 'x')) { if (!up) send({ type: 'copy', cut: k === 'x' }); return }
    const it = { type: 'key', key: e.key, code: e.code, keyCode: e.keyCode, modifiers: bits(e) }
    // AltGr is said as Ctrl and Alt: what it writes is a letter all the same.
    const letter = e.key.length === 1 && (!command || e.getModifierState('AltGraph'))
    send(up ? { ...it, event: 'keyUp' } : letter ? { ...it, event: 'keyDown', text: e.key, ...(command ? { modifiers: 0 } : {}) } : e.key === 'Enter' ? { ...it, event: 'keyDown', text: '\r' } : { ...it, event: 'rawKeyDown' })
  }
  const drag = (e: DragEvent) => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy' } }
  const drop = (e: DragEvent) => { if (e.dataTransfer.files.length) { e.preventDefault(); void live.giveFiles([...e.dataTransfer.files], at(e)) } }
  const paste = (e: ClipboardEvent) => { const text = e.clipboardData.getData('text'); if (text) { e.preventDefault(); send({ type: 'text', text }) } }

  return (
    <div className="br-stage" data-turn={own || state !== 'open' ? undefined : turn.held ? 'yours' : turn.acting ? 'demido' : undefined}>
      <div className="br-stage__page lb__view" ref={live.view} tabIndex={-1} data-tool={marks.tool} style={using && state === 'open' ? { cursor: live.cursor } : undefined}
        onMouseDown={down} onMouseMove={move} onMouseUp={up} onMouseLeave={marks.leave} onContextMenu={(e) => e.preventDefault()}
        onWheel={(e) => { if (using && !e.ctrlKey && !e.metaKey) mouse('mouseWheel', e, { deltaX: e.deltaX, deltaY: e.deltaY, button: 'none' }) }}
        onPointerDown={touch} onPointerMove={touch} onPointerUp={touch} onPointerCancel={touch}
        onDragOver={drag} onDrop={drop} onKeyDown={(e) => key(e)} onKeyUp={(e) => key(e, true)} onPaste={paste}>
        {/* Where the keys go, so that an input method can put words together in it before they are written. */}
        <textarea ref={live.keys} className="br-stage__keys" aria-label="Type into the page" autoComplete="off" spellCheck={false}
          onCompositionUpdate={(e) => send({ type: 'ime', text: e.data, start: e.data.length, end: e.data.length })}
          onCompositionEnd={(e) => { send({ type: 'text', text: e.data }); e.currentTarget.value = '' }}
          onInput={(e) => { if (!(e.nativeEvent as InputEvent).isComposing) e.currentTarget.value = '' }} />
        <canvas ref={live.canvas} role="img" aria-label={tab?.title || 'The page'} />
      </div>
      <MarksDrawn live={live} marks={marks} />
      {live.loading && <span className="br-stage__line" role="progressbar" aria-label="The page is loading" />}
      {state !== 'open' ? <NotThere live={live} /> : live.failed ? <NotOpened live={live} /> : empty && <div className="br-stage__cover br-stage__start">{start}</div>}
      {state === 'open' && <Asks live={live} profile={profile} />}
      {state === 'open' && live.box && <BoxOver key={live.box.id} live={live} box={live.box} />}
      {live.finding && <FindBar live={live} />}
      {state === 'open' && !own && !empty && !live.failed && <MarksTools live={live} marks={marks} />}
      <PageMenu live={live} at={pressedAt.current} />
    </div>
  )
}

/** The browser is not there: it is being reached, it stopped, or it was never downloaded. */
function NotThere({ live }: { live: Live }) {
  const [program, setProgram] = useState<{ offered: boolean; size: number | null } | null>(null)
  const [coming, setComing] = useState(false)
  const none = live.state === 'none'
  useEffect(() => {
    if (!none) return
    let gone = false
    void coreGet<{ offered: boolean }>('/browser').then(async ({ offered }) => {
      const size = offered ? await coreGet<{ size: number | null }>('/browser/latest').then((l) => l.size, () => null) : null
      if (!gone) setProgram({ offered, size })
    }, () => { if (!gone) setProgram({ offered: true, size: null }) })
    return () => { gone = true }
  }, [none])
  const download = async () => {
    setComing(true)
    try { await coreSend('POST', '/browser'); toast('Demido’s browser is downloaded.', undefined, 'task-done'); live.again() } catch (e) { toast(`Not downloaded. ${(e as Error).message}`, undefined, 'task-failed') }
    setComing(false)
  }
  return (
    <div className="br-stage__cover">
      {live.state === 'connecting' || (none && !program) ? <Glyph name="task-running" busy label="Opening the browser" />
        : none ? (program!.offered
          ? <Empty icon={Globe} title="The browser is not here yet" text="It is a program of its own. Your other browsers stay as they are." action={<Button variant="primary" disabled={coming} onClick={() => void download()}><Icon icon={Download} size="sm" />{coming ? 'Downloading…' : `Download${program!.size ? ` (${shortSize(program!.size)})` : ''}`}</Button>} />
          : <Empty icon={Globe} title="No browser for this system" text="It runs on Linux, on macOS, and on 64-bit Windows." />)
        : <Empty icon={Unplug} title="The browser stopped" text={live.problem ?? 'Its tabs are where you left them.'} action={<Button variant="primary" onClick={live.again}>Open it again</Button>} />}
    </div>
  )
}

function NotOpened({ live }: { live: Live }) {
  const why = whyNot(live.failed!.said, live.failed!.address)
  return (
    <div className="br-stage__cover" role="alert">
      <Empty icon={Unplug} title={why.title} text={why.text} action={<>
        <Button variant="primary" onClick={() => live.reload()}><Icon icon={RotateCw} size="sm" />Try again</Button>
        {live.canBack && <Button onClick={live.back}>Back</Button>}
      </>} />
    </div>
  )
}

/** What the person has to know or say about the page now, one line under the other at its top. */
function Asks({ live, profile }: { live: Live; profile: string | null }) {
  const { turn, asksFiles, notOpened, wants, own } = live
  const profiles = useBrowser((s) => s.profiles)
  const pick = useRef<HTMLInputElement>(null)
  const them = asksFiles === 'several'
  return (
    <div className="br-asks" role="status">
      {!own && turn.held && (
        <p className="br-asks__one" data-turn="yours"><Icon icon={Hand} size="sm" /><span>{turn.waiting ? 'You have the browser, and Demido is waiting for it.' : 'You have the browser. Demido waits until you give it back.'}</span>
          <Button size="sm" variant="primary" onClick={() => live.hold(false)}>Give it back</Button></p>
      )}
      {!own && !turn.held && turn.acting && (
        <p className="br-asks__one" data-turn="demido"><Glyph name="task-running" busy tone="live" /><span>Demido is {doing(turn.acting)}</span>
          <Button size="sm" onClick={() => live.hold(true)}>Take over</Button></p>
      )}
      {asksFiles && (
        <p className="br-asks__one"><Icon icon={FileUp} size="sm" /><span>The page asks for {them ? 'files' : 'a file'}. Only you choose {them ? 'them' : 'it'}.</span>
          <Button size="sm" variant="primary" onClick={() => pick.current?.click()}>Choose…</Button>
          <Button size="sm" variant="ghost" onClick={live.noFiles}>Not now</Button></p>
      )}
      {notOpened && (
        <p className="br-asks__one"><Icon icon={AppWindow} size="sm" /><span>The page wants to open another one, at {host(notOpened)}.</span>
          <Button size="sm" onClick={() => live.openOther(true)}>Open it</Button>
          <Button size="sm" variant="primary" onClick={() => live.openOther(false)}>Do not</Button></p>
      )}
      {wants.length > 0 && (
        <p className="br-asks__one"><Icon icon={ShieldQuestion} size="sm" /><span>This server’s page wants to load from {wants.join(', ')}. What is in the session’s folder could be sent there.</span>
          <Button size="sm" onClick={() => live.mayLoad(true)}>Let it</Button>
          <Button size="sm" variant="primary" onClick={() => live.mayLoad(false)}>Do not</Button></p>
      )}
      <NoSound live={live} profile={profile} />
      {live.password && (
        <p className="br-asks__one" data-quiet=""><Icon icon={KeyRound} size="sm" /><span>{profile === 'private'
          ? own ? 'What you sign in to here is forgotten when these tabs close.' : 'What you sign in to here, the model can use in this session. It is forgotten when its browser closes.'
          : `What you sign in to here is kept in ${nameOf(profiles, profile ?? 'mine')}. ${profiles?.find((p) => p.id === profile)?.alone ? 'It is yours alone: no session uses it.' : 'Every session that uses it can act as you there.'}`}</span></p>
      )}
      <input ref={pick} type="file" hidden multiple={them} aria-label="Files for the page" onChange={(e) => { const files = [...(e.target.files ?? [])]; e.target.value = ''; void live.giveFiles(files) }} />
    </div>
  )
}

function FindBar({ live }: { live: Live }) {
  const { text, count, at, asked } = live.finding!
  const box = useRef<HTMLInputElement>(null)
  useEffect(() => { box.current?.focus(); box.current?.select() }, [asked])
  const press = (e: KeyboardEvent) => {
    if (e.key === 'Escape') { e.preventDefault(); live.closeFind() }
    else if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); live.find(text, e.shiftKey) }
  }
  return (
    <div className="br-find" role="search">
      <input ref={box} className="d-input" aria-label="Find in the page" placeholder="Find in the page" value={text} spellCheck={false} onChange={(e) => live.find(e.target.value)} onKeyDown={press} />
      <span className="br-find__count" aria-live="polite">{text && (count ? `${at} of ${count}` : 'None')}</span>
      <Button size="sm" variant="ghost" iconOnly aria-label="The one before" disabled={!count} onClick={() => live.find(text, true)}><Icon icon={ChevronUp} size="sm" /></Button>
      <Button size="sm" variant="ghost" iconOnly aria-label="The next" disabled={!count} onClick={() => live.find(text)}><Icon icon={ChevronDown} size="sm" /></Button>
      <Button size="sm" variant="ghost" iconOnly aria-label="Close" onClick={live.closeFind}><Icon icon={X} size="sm" /></Button>
    </div>
  )
}

/** Demido's own menu of what a right click landed on, where the page left it to the browser. */
function PageMenu({ live, at }: { live: Live; at: { x: number; y: number } }) {
  const { there, send } = live
  return <MenuAt at={there && at} items={there ? itemsOf(there) : []} onClose={() => { live.closeMenu(); live.toPage() }} />

  function itemsOf({ link, picture, chosen, editable }: There): MenuEntry[] {
    const words = chosen.replace(/\s+/g, ' ').trim()
    const icon = (i: typeof Link) => <Icon icon={i} size="sm" />
    const paste = async () => {
      try { const text = await navigator.clipboard.readText(); if (text) send({ type: 'text', text }) } catch { toast('Paste with Ctrl+V: this browser does not let Demido read your clipboard from a menu.') }
    }
    const all = () => { for (const event of ['rawKeyDown', 'keyUp']) send({ type: 'key', event, key: 'a', code: 'KeyA', keyCode: 65, modifiers: 2 }) }
    const groups: MenuEntry[][] = [
      link ? [{ label: 'Open the link in a new tab', lead: icon(ExternalLink), onSelect: () => live.newTab(link) }, { label: 'Copy the link’s address', lead: icon(Link), onSelect: () => void copyText(link) }] : [],
      picture && /^https?:/.test(picture) ? [{ label: 'Open the picture in a new tab', lead: icon(ImageIcon), onSelect: () => live.newTab(picture) }, { label: 'Copy the picture’s address', lead: icon(Link), onSelect: () => void copyText(picture) }] : [],
      words ? [{ label: 'Copy', hint: 'Ctrl+C', lead: icon(Copy), onSelect: () => send({ type: 'copy' }) }, { label: `Search for “${flat(words, 30)}”`, lead: icon(Search), onSelect: () => live.newTab(words.slice(0, 200)) }] : [],
      editable ? [{ label: 'Paste', hint: 'Ctrl+V', lead: icon(ClipboardPaste), onSelect: () => void paste() }, { label: 'Select all', hint: 'Ctrl+A', lead: icon(TextSelect), onSelect: all }] : [],
      [
        { label: 'Back', hint: 'Alt+Left', lead: icon(ArrowLeft), disabled: !live.canBack, onSelect: live.back },
        { label: 'Forward', hint: 'Alt+Right', lead: icon(ArrowRight), disabled: !live.canForward, onSelect: live.forward },
        { label: 'Reload', hint: 'Ctrl+R', lead: icon(RotateCw), onSelect: () => live.reload() },
        { label: 'Find in the page', hint: 'Ctrl+F', lead: icon(Search), onSelect: live.openFind },
      ],
    ]
    return groups.filter((g) => g.length).flatMap((g, i): MenuEntry[] => (i ? [{ kind: 'sep' }, ...g] : g))
  }
}
