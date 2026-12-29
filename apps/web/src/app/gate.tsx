/* The whole window for one thing: signing in, or that this browser was signed out. It is over everything, as the lock of a
   computer is, and what is under it can be neither seen, pressed nor read out.

   Behind it are Demido's own colours and never the person's wallpaper, and on it nothing but the time: whoever opens the
   address from elsewhere learns nothing about whose Demido it is. */
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import logo from '@brand/logo/demido-symbol-small.svg?raw'
import { useConnection } from '@/data/core'
import { meshCss, wallpaperStyle, type Mesh } from '@/data/wallpaper'
import { Button, Signal } from '@/ui'
import { clock, namedDay } from '@/ui/format'
import { eachPage } from '@/ui/pages'
import { reloadWindow } from './reload'
import './gate.css'

/* "Tide", one of Demido's own wallpapers, as the core's catalogue has it: before the sign-in the core gives none. */
const DARK: Mesh = { base: '#0a0f1a', blobs: [{ at: [15, 80], size: 70, colour: '#1c4f9c', strength: 0.55 }, { at: [80, 20], size: 65, colour: '#0f7c99', strength: 0.5 }, { at: [60, 60], size: 50, colour: '#2a6fd1', strength: 0.3 }, { at: [95, 95], size: 45, colour: '#132a5c', strength: 0.6 }] }
const LIGHT: Mesh = { base: '#f2f6fb', blobs: [{ at: [15, 80], size: 70, colour: '#b8d3f5', strength: 0.75 }, { at: [80, 20], size: 65, colour: '#b3e3ee', strength: 0.7 }, { at: [55, 55], size: 55, colour: '#d3e3fa', strength: 0.6 }, { at: [95, 95], size: 45, colour: '#c5d0f0', strength: 0.6 }] }
const SKY = wallpaperStyle({ dark: meshCss(DARK), light: meshCss(LIGHT), grain: true, said: 'Tide' })

function Clock() {
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    const t = setInterval(() => setNow((was) => { const d = new Date(); return d.getMinutes() === was.getMinutes() && d.toDateString() === was.toDateString() ? was : d }), 1000)
    return () => clearInterval(t)
  }, [])
  return (
    <time className="gate__clock" dateTime={now.toISOString()}>
      <span className="gate__time">{clock(now.getTime())}</span>
      <span className="gate__day">{namedDay(now.getTime())}</span>
    </time>
  )
}

/** Covers a window that was taken out of Demido, and all that is put into it later: seen, pressed and read out it is none
    of it. What it is for is said on the window itself. */
function cover(doc: Document): () => void {
  const over = doc.createElement('div')
  over.className = 'gate gate--out'
  over.textContent = 'Demido is locked in this browser. Its own window says why.'
  doc.documentElement.append(over)
  doc.body.setAttribute('inert', '')
  doc.body.style.visibility = 'hidden'
  const keys = (e: Event) => e.stopImmediatePropagation()
  doc.defaultView?.addEventListener('keydown', keys, true)
  return () => {
    over.remove()
    doc.body.removeAttribute('inert')
    doc.body.style.visibility = ''
    doc.defaultView?.removeEventListener('keydown', keys, true)
  }
}

export function Gate({ title, sub, children }: { title: string; sub?: ReactNode; children: ReactNode }) {
  const box = useRef<HTMLElement>(null)
  useLayoutEffect(() => {
    const own = box.current!
    const under = [...document.body.children].filter((e) => e !== own && !e.hasAttribute('inert'))
    under.forEach((e) => e.setAttribute('inert', ''))
    const was = document.activeElement as HTMLElement | null
    if (!own.contains(was)) (own.querySelector<HTMLElement>('[data-first]') ?? own).focus({ preventScroll: true })
    // The window's own keys (the search, the windows) are for what is under it. What the browser does with a key stays.
    const keys = (e: KeyboardEvent) => { if (!own.contains(e.target as Node) || e.ctrlKey || e.metaKey || e.altKey || /^F\d/.test(e.key)) e.stopPropagation() }
    window.addEventListener('keydown', keys, true)
    const uncover: (() => void)[] = []
    const noMore = eachPage((doc) => { if (doc !== document) uncover.push(cover(doc)) })
    return () => {
      noMore()
      uncover.forEach((u) => u())
      window.removeEventListener('keydown', keys, true)
      under.forEach((e) => e.removeAttribute('inert'))
      was?.focus?.({ preventScroll: true })
    }
  }, [])
  return createPortal(
    <main ref={box} className="gate" aria-labelledby="gate-title" tabIndex={-1}>
      <div className="wp gate__sky" data-grain="" style={SKY} aria-hidden="true"><div className="wp__paint" /></div>
      <Clock />
      <div className="gate__card">
        <span className="gate__mark" aria-hidden="true" dangerouslySetInnerHTML={{ __html: logo }} />
        <div className="gate__heads">
          <h1 className="d-type-title-3" id="gate-title">{title}</h1>
          {sub && <p className="gate__sub">{sub}</p>}
        </div>
        {children}
      </div>
    </main>,
    document.body,
  )
}

/** This browser was let in and is not any more. What was on the screen is covered at once: it may have been signed out
    because the device is in other hands. Signed in again in another tab, it goes by itself. */
export function SignedOut() {
  const signedOut = useConnection((s) => s.signedOut)
  const [away, setAway] = useState(false)
  if (!signedOut) return null
  return (
    <Gate title="This browser was signed out">
      <p className="gate__text">It was signed out of Demido from elsewhere, or its sign-in ran out. Messages you have not sent are kept in this browser.</p>
      {away && <Signal level="caution">Demido is not answering. Try again in a moment.</Signal>}
      <Button variant="primary" size="lg" className="gate__wide" data-first="" onClick={() => void reloadWindow().then((done) => setAway(!done))}>Sign in</Button>
    </Gate>
  )
}
