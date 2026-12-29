/* Voice mode (DECISIONS V1 to V7): its own screen, without the navigation, for a conversation with the core.
   The microphone is open while the screen is; Demido answers when your sentence is finished, and stops when
   you speak over it. A talk is a session (IDEAS 43): opened from a session it goes
   on in it, opened on its own it is a new one, and either can be carried on by typing. */
import { useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { useNavigate, useSearchParams } from 'react-router'
import { ArrowLeft, CornerDownLeft, Keyboard, Mic, MicOff, RotateCcw, ScrollText, Square } from 'lucide-react'
import { pictureOf, useCharacters, watchCharacters } from '@/data/characters'
import { useCalled } from '@/data/model-names'
import { useReal } from '@/data/real-sessions'
import { useSetting } from '@/data/settings'
import { Conversation, type Snapshot } from '@/data/voice'
import { Button, Glyph, Icon, Signal, Tip } from '@/ui'
import { plural } from '@/ui/format'
import { Face } from '@/ui/list'
import { inField, inFront, useKeysHere } from '@/ui/keys'
import { BARS, EYES, HALOS, STEMS } from './symbol'
import { FIRST, useVoices, voiceName } from './voices'
import { useAnswers, useGone, useWeb, wordsGo } from './where'

/** `who`: Demido, or the character that is talked with. */
function stateOf(s: Snapshot, who: string): string {
  switch (s.phase) {
    case 'starting': return 'Starting: opening the microphone and loading the voice'
    case 'hearing': return `${who} is listening to you`
    case 'waiting': return `${who} waits for you to finish`
    case 'thinking': return `${who} is thinking`
    case 'speaking': return `${who} is speaking`
    case 'closed': return 'The talk has ended'
    default: return s.muted ? 'The microphone is off' : `${who} is listening`
  }
}
const tail = (text: string) => text.split(/(?<=[.?!]) /).slice(-2).join(' ')

/** A talk as it began: what is set meanwhile is for the next one. */
interface Begun { talk: Conversation; voice: string; stops: boolean }
const NOT_YET: Snapshot = { phase: 'starting', lines: [], problem: null, model: null, session: null, muted: false }
const never = () => () => {}

/** Begins a talk once it is known who answers in it, and ends it when the screen is left. `session`: the one it goes on in;
    `character`: who a new one is with (DECISIONS E7). `again` begins once more, in the session it had. */
function useTalk(session: string | undefined, character: string | undefined) {
  const voice = useSetting<string>('voice.real', FIRST)
  const stops = useSetting('voice.bargeIn', true)
  const answers = useAnswers()
  const all = useCharacters((s) => s.list), unread = useCharacters((s) => !s.list && !s.error)
  useEffect(() => watchCharacters(), [])
  const set = character ? all?.find((c) => c.id === character)?.model ?? undefined : undefined
  const gone = useGone(set), own = gone ? undefined : set
  // A session has its model, and a character may; only for another talk is one named. With a character whose own model is gone
  // the core would begin a talk without the character, so one that is there is named for it.
  const ask = own ? undefined : gone ? answers?.model ?? answers?.ask : answers?.ask
  const known = Boolean(session) || (answers !== null && !(character && unread))
  const [begun, setBegun] = useState<Begun | null>(null)
  const [round, setRound] = useState(0)
  const goesOn = useRef(session)
  useEffect(() => {
    if (!known) return
    const talk = new Conversation({ voice, bargeIn: stops, session: goesOn.current, character, model: goesOn.current ? undefined : ask })
    // Ended from the other side too: the microphone is closed with it, and does not stay open for nobody.
    let over = false
    const end = () => { if (!over) { over = true; talk.close() } }
    const off = talk.subscribe(() => { if (talk.getSnapshot().phase === 'closed') end() })
    setBegun({ talk, voice, stops })
    void talk.start()
    return () => { off(); end() }
  }, [known, round]) // eslint-disable-line react-hooks/exhaustive-deps
  const s = useSyncExternalStore(begun?.talk.subscribe ?? never, begun?.talk.getSnapshot ?? (() => NOT_YET))
  // Its own model is gone, and the talk is a new one: who answers in its place is said.
  return { ...begun, s, own, answers, instead: gone && !session ? set : undefined, again: () => { goesOn.current = s.session ?? goesOn.current; setRound((n) => n + 1) } }
}

export function VoiceMode() {
  const [params] = useSearchParams()
  const session = params.get('session') ?? undefined, character = params.get('character') ?? undefined
  // Another session or character is another talk.
  return <Talk key={`${session} ${character}`} session={session} character={character} />
}

function Talk({ session, character }: { session?: string; character?: string }) {
  const navigate = useNavigate()
  const { talk, voice = FIRST, stops = true, s, own, answers, instead, again } = useTalk(session, character)
  const called = useCalled()
  const voices = useVoices()
  const web = useWeb()
  const [log, setLog] = useState(false)
  const mark = useRef<SVGGElement>(null)
  const eyes = useRef<(SVGGElement | null)[]>([])
  const halos = useRef<(SVGGElement | null)[]>([])
  const line = useRef<HTMLDivElement>(null)
  const logBox = useRef<HTMLElement>(null)
  const leave = () => ((window.history.state as { idx?: number } | null)?.idx ? navigate(-1) : navigate('/voice'))
  // Who is talked with: the character asked for, or the one its session is set to.
  const setTo = useReal((r) => r.list?.find((x) => x.id === (s.session ?? session))?.character_id) ?? character
  const c = useCharacters((r) => r.list?.find((x) => x.id === setTo))
  const who = c?.name ?? 'Demido'
  useEffect(() => { if (talk) talk.who = who }, [talk, who])
  // The model in it once the core has said so; before that, the one that will be.
  const its = useReal((r) => r.list?.find((x) => x.id === session)?.model)
  const model = s.model ?? its ?? own ?? answers?.model ?? null
  const goes = s.model || its || own || (!session && answers && !answers.none) ? wordsGo(model, web).text : ''

  // The loudness of each side, drawn straight onto the elements every frame: React would be too slow for it.
  useEffect(() => {
    if (!talk) return
    const calm = window.matchMedia('(prefers-reduced-motion: reduce)')
    const late = HALOS.map(() => 0)
    let slowUser = 0
    let last = performance.now()
    let raf = 0
    const frame = (now: number) => {
      const dt = Math.min(now - last, 100)
      last = now
      talk.tick()
      const still = calm.matches
      const m = talk.modelLevel
      const u = talk.userLevel
      HALOS.forEach((h, i) => {
        late[i] += (m - late[i]) * (1 - Math.exp(-dt / h.lag))
        const el = halos.current[i]
        if (!el) return
        el.style.transform = `scale(${still ? h.base : h.base + late[i] * h.spread})`
        el.style.opacity = String(late[i] * h.alpha)
      })
      if (mark.current) mark.current.style.transform = still ? '' : `scale(${1 + m * 0.05})`
      for (const el of eyes.current) if (el) el.style.transform = still ? '' : `scale(${1 + m * 0.28})`
      slowUser += (u - slowUser) * (1 - Math.exp(-dt / 400))
      const bars = line.current?.children
      if (bars) {
        for (let i = 0; i < bars.length; i++) {
          const b = BARS[i]
          const y = still ? slowUser * b.shape * 0.8 : u * b.shape * (0.55 + 0.45 * Math.sin(now / b.period + b.phase))
          ;(bars[i] as HTMLElement).style.transform = `scaleY(${0.07 + y * 0.93})`
        }
      }
      raf = requestAnimationFrame(frame)
    }
    raf = requestAnimationFrame(frame)
    return () => cancelAnimationFrame(raf)
  }, [talk])

  // Enter: answer now. M: the microphone. Escape: leave.
  const screen = useRef<HTMLDivElement>(null)
  useKeysHere(screen, true, (e) => {
    if (e.key === 'Escape') { e.preventDefault(); leave() }
    else if (e.key === 'Enter' && !(e.target as Element | null)?.closest?.('button, a, input, textarea')) { e.preventDefault(); talk?.answerNow() }
    else if (e.key.toLowerCase() === 'm' && !e.ctrlKey && !e.metaKey && !e.altKey && !inField(e)) { e.preventDefault(); talk?.setMuted(!s.muted) }
  })
  // The keys above are for this screen, so the keyboard comes to it when it opens in front.
  useEffect(() => { if (inFront(screen.current)) screen.current?.focus({ preventScroll: true }) }, [])
  useEffect(() => { if (logBox.current) logBox.current.scrollTop = logBox.current.scrollHeight }, [s.lines, log])

  const said = s.lines.filter((l) => l.who !== 'event')
  const lastDemido = [...said].reverse().find((l) => l.who === 'demido')
  const lastYou = [...said].reverse().find((l) => l.who === 'you')
  const ended = s.phase === 'closed'
  return (
    <div className="talk" ref={screen} tabIndex={-1} data-phase={s.phase === 'hearing' ? 'listening' : s.phase} data-talking={s.phase === 'hearing' ? '' : undefined} data-log={log ? '' : undefined}>
      <header className="talk__bar">
        <Tip label="Leave voice mode · Esc" side="bottom">
          <Button variant="ghost" iconOnly aria-label="Leave voice mode" onClick={leave}><Icon icon={ArrowLeft} /></Button>
        </Tip>
        {c && <Face size="sm" name={c.name} seed={c.id} picture={pictureOf(c)} />}
        <h1 className="talk__title" dir="auto">{c ? c.name : 'Voice mode'}</h1>
        {s.model && <span className="talk__who" title={s.model}><Glyph name="model-loaded" tone="live" label="Model" />{called(s.model)}{voices.length > 0 && ` · ${voiceName(voices, c?.voice ?? voice)}`}</span>}
        <span className="app-spacer" />
        {s.session && <Tip label="Open this talk as a session, to go on by typing" side="bottom"><Button variant="ghost" size="sm" onClick={() => navigate(`/sessions/${encodeURIComponent(s.session ?? '')}`, { replace: true })}><Icon icon={Keyboard} size="sm" />Continue by typing</Button></Tip>}
        <Button variant="ghost" size="sm" pressed={log} onClick={() => setLog(!log)}><Icon icon={ScrollText} size="sm" />Transcript</Button>
      </header>

      <section className="talk__stage" aria-label={who}>
        <svg className="talk__mark" viewBox="0 0 256 256" role="img" aria-label={stateOf(s, who)}>
          {HALOS.map((_, i) => (
            <g key={i} ref={(el) => { halos.current[i] = el }} style={{ opacity: 0 }}>
              <circle className="talk__halo" cx="128" cy="128" r="118.28" />
            </g>
          ))}
          <g ref={mark} fill="none" stroke="currentColor" strokeWidth="17.37">
            <circle cx="128" cy="128" r="118.28" strokeWidth="15.44" />
            {STEMS.map((d) => <path key={d} d={d} />)}
            <path d="M74.19 160.54L103.87 141.77" strokeLinecap="round" />
            {EYES.map((d, i) => (
              <g key={d} className="talk__eye" ref={(el) => { eyes.current[i] = el }}>
                <path className="talk__lid" d={d} fill="currentColor" stroke="none" />
              </g>
            ))}
          </g>
        </svg>
        <p className="talk__state" role="status">{(s.phase === 'thinking' || s.phase === 'starting') && <Glyph name="task-running" busy />}{stateOf(s, who)}</p>
        <p className="talk__words" data-live={lastDemido?.live ? '' : undefined}>
          {lastDemido && <>{tail(lastDemido.text)}{lastDemido.cut && <> <span className="d-badge d-badge--outline">Stopped here</span></>}</>}
        </p>
      </section>

      <section className="talk__you" aria-label="You">
        {(s.problem || ended) && <Signal level="caution" actions={ended && (instead && !s.session ? <Button size="sm" onClick={() => navigate(`/characters/${encodeURIComponent(character!)}`)}>Choose its model</Button> : <Button size="sm" onClick={() => navigate('/voice')}>See what voice needs</Button>)}>{s.problem ?? 'The connection was lost. Nothing you say is heard now.'}</Signal>}
        {instead && !ended && <Signal level="note" actions={<Button size="sm" onClick={() => navigate(`/characters/${encodeURIComponent(character!)}`)}>Choose its model</Button>}>{who}’s own model, {called(instead)}, is not here any more.{model ? ` ${called(model)} answers in its place.` : ' Another answers in its place.'}</Signal>}
        <p className="talk__heard" data-live={s.phase === 'hearing' ? '' : undefined}>
          {ended ? lastYou?.text : s.muted ? <><Icon icon={MicOff} size="sm" /> The microphone is off.</> : lastYou ? lastYou.text : `Speak. ${who} answers when your sentence is finished, and waits if you stop to think.`}
        </p>
        <div className="talk__line" ref={line} aria-hidden="true">{BARS.map((_, i) => <span key={i} />)}</div>
        <div className="talk__controls">
          {ended ? <Button size="lg" variant="primary" onClick={again}><Icon icon={RotateCcw} />{s.session ? 'Go on talking' : 'Try again'}</Button> : <>
            <Tip label={<>The microphone, on and off <kbd className="d-kbd">M</kbd></>}><Button size="lg" pressed={!s.muted} onClick={() => talk?.setMuted(!s.muted)}><Icon icon={s.muted ? MicOff : Mic} />{s.muted ? 'Microphone off' : 'Microphone on'}</Button></Tip>
            <Tip label="Do not wait for the end of the sentence">
              <Button size="lg" variant="ghost" disabled={s.phase !== 'waiting' && s.phase !== 'hearing'} onClick={() => talk?.answerNow()}><Icon icon={CornerDownLeft} />Answer now <kbd className="d-kbd">Enter</kbd></Button>
            </Tip>
            <Button size="lg" variant="ghost" disabled={s.phase !== 'speaking' && s.phase !== 'thinking'} onClick={() => talk?.stopSpeaking()}><Icon icon={Square} size="sm" />Stop</Button>
          </>}
        </div>
        <p className="talk__note">What you say becomes text on this computer, and the voice is made here too. {goes} {stops ? 'Speak over it and it stops.' : 'The microphone is closed while it speaks.'}</p>
      </section>

      {log && (
        <aside className="talk__log" aria-label="Transcript" ref={logBox}>
          <h2 className="talk__log-title">Transcript <span>{plural(said.length, 'turn')}</span></h2>
          {s.lines.length === 0 && <p className="d-type-caption d-text-tertiary">Nothing has been said yet.</p>}
          <ol>
            {s.lines.map((l) => l.who === 'event'
              ? <li key={l.id} className="talk__event">{l.text}</li>
              : <li key={l.id} data-who={l.who}><span className="talk__log-who">{l.who === 'you' ? 'You' : who}</span><p dir="auto">{l.text}{l.live && '…'}{l.cut && <> <span className="d-badge d-badge--outline">Stopped here</span></>}</p></li>)}
          </ol>
        </aside>
      )}
    </div>
  )
}
