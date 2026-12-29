/* How a model runs on this computer: how much of a conversation it has room for, and what of it is on the graphics card and
   what in the computer's memory (DECISIONS K37, K41). Demido decides unless the person does. */
import { Cpu, Layers, MemoryStick, Ruler } from 'lucide-react'
import { setContext, setSetup, useLocal, type EngineStatus, type LocalModel, type Way } from '@/data/local-models'
import { Section, Segmented, Select, SettingRow } from '@/ui'
import { gb, tokens } from './words'

const ROOMS = [2048, 4096, 8192, 16384, 32768, 65536, 131072]
/** The card's memory a person can give the experts used most, in MiB, besides fitting it as the model loads. */
const CACHES = [1024, 2048, 3072, 4096, 6144, 8192]

function RoomRow({ m, e }: { m: LocalModel; e: EngineStatus }) {
  const usual = e.automatic ? m.context : e.context
  const first = e.automatic ? (m.own_context ? 'Worked out for it' : `${tokens(m.context)}, worked out`) : `${tokens(e.context)}, as every model`
  const own = [...new Set([...ROOMS.filter((c) => m.context_length === null || c <= m.context_length), ...(m.own_context ? [m.context] : [])])].filter((c) => m.own_context || c !== usual).sort((a, b) => a - b)
  return (
    <SettingRow icon={Ruler} label="Room for a conversation" desc="More holds a longer conversation, and takes more memory." changed={m.own_context} onReset={() => void setContext(m.id, null)}
      details={<>
        <p>{e.automatic ? 'Left to Demido, it is worked out from what the model takes on your graphics card, once it has been loaded; a new figure is used when the runtime next starts.' : 'Without a figure of its own it has the one every model has, in Settings.'}</p>
        <p>Changing it starts the runtime again, unless an answer is being written.{m.context_length !== null ? ` The most it can hold is ${tokens(m.context_length)}, as it says itself.` : ''}</p>
      </>}>
      <Select label={`Room for a conversation with ${m.id}`} value={m.own_context ? String(m.context) : 'default'} onChange={(v) => void setContext(m.id, v === 'default' ? null : Number(v))}
        options={[{ value: 'default', label: first }, ...own.map((c) => ({ value: String(c), label: tokens(c) }))]} />
    </SettingRow>
  )
}

/** Where a model made of experts is: all on the card, or its experts in the computer's memory, those used most on the card. */
function ExpertRows({ m }: { m: LocalModel }) {
  const st = m.setup, loaded = m.state !== 'unloaded'
  // A figure of the person's own stays theirs when they change how it runs; all on the card has no cache.
  const choose = (w: Way) => void setSetup(m.id, w, w === 'card' ? null : st.own_cache ? st.cache_mib : null)
  const figures = st.own_cache && st.cache_mib !== null && !CACHES.includes(st.cache_mib) ? [...CACHES, st.cache_mib].sort((a, b) => a - b) : CACHES
  const bigger = st.experts_mb !== null && st.memory_mb > 0 && st.experts_mb > st.memory_mb
  const now = st.cache_mib === null ? 'Fitted to what is free as it loads.' : st.cache_mib === 0 ? `None now${loaded ? ', as it is loaded' : ''}.` : `${gb(st.cache_mib)} now${loaded ? ', as it is loaded' : ''}.`
  return (
    <>
      <SettingRow icon={Cpu} label="Where it runs" desc={`${st.experts_in_memory ? 'Its experts are in the computer’s memory.' : 'All of it is on the graphics card.'} ${st.why}`}
        details={<p>It is made of {st.experts} experts and uses a few of them for each word. They can stay in the computer’s memory while the rest is on the graphics card, with those used most kept on the card in the room left. Slower than all of it on the card, but a model far larger than the card runs. One answer at a time then, with every processor core at work.</p>}>
        <Segmented<Way> small label={`Where ${m.id} runs`} value={st.chosen} onChange={choose} options={[{ value: 'auto', label: 'Automatic' }, { value: 'card', label: 'Graphics card' }, { value: 'experts', label: 'Card and memory' }]} />
      </SettingRow>
      {st.experts_in_memory && (
        <>
          <SettingRow icon={MemoryStick} label="In the computer’s memory" desc={bigger ? `More than this computer’s ${gb(st.memory_mb)}: the rest is read from the disk as it is used, which is slower. Close other large programs.` : st.experts_mb === null ? 'Measured the first time the runtime looks at it this way.' : 'Its experts.'}>
            <span className="mdl-value">{st.experts_mb !== null ? gb(st.experts_mb) : 'Not measured yet'}</span>
          </SettingRow>
          <SettingRow icon={Layers} label="Experts kept on the card" desc={`${now} More of them there is faster.`} changed={st.own_cache} onReset={() => void setSetup(m.id, st.chosen === 'auto' ? 'experts' : st.chosen, null)}
            details={<p>Fitted, they take what is free on the card when it loads, less the memory kept free.</p>}>
            <Select label={`The card’s memory for the experts of ${m.id}`} value={st.own_cache && st.cache_mib !== null ? String(st.cache_mib) : 'auto'} onChange={(v) => void setSetup(m.id, st.chosen === 'auto' ? 'experts' : st.chosen, v === 'auto' ? null : Number(v))}
              options={[{ value: 'auto', label: 'Fitted as it loads' }, ...figures.map((c) => ({ value: String(c), label: gb(c) }))]} />
          </SettingRow>
        </>
      )}
    </>
  )
}

/** Where a dense model larger than the card is: every layer on the card, the larger part of its first layers beside it. Shown
    when it runs so, or the person chose; one that fits is all on the card and needs no choice. */
function DenseRows({ m }: { m: LocalModel }) {
  const st = m.setup
  if (st.layers === null || (st.chosen === 'auto' && !st.ffn_in_memory)) return null
  return (
    <>
      <SettingRow icon={Cpu} label="Where it runs" desc={`${st.ffn_in_memory ? 'Part of its first layers is in the computer’s memory.' : 'All of it is on the graphics card, as far as it fits.'} ${st.why}`}
        details={<p>It uses all of itself for each word. Larger than the graphics card, every layer stays on the card with the whole conversation, and the larger part of the first layers stays in the computer’s memory. Slower than all of it on the card, but it runs, and keeps its speed as a conversation grows. Every processor core is at work then.</p>}>
        <Segmented<Way> small label={`Where ${m.id} runs`} value={st.chosen === 'experts' ? 'auto' : st.chosen} onChange={(w) => void setSetup(m.id, w, null)} options={[{ value: 'auto', label: 'Automatic' }, { value: 'card', label: 'Graphics card' }, { value: 'ffn', label: 'Card and memory' }]} />
      </SettingRow>
      {st.ffn_in_memory && (
        <SettingRow icon={MemoryStick} label="In the computer’s memory" desc={st.ffn_layers === null ? 'How many layers’ is worked out from what is free on the card as it loads.' : 'As few as leave the rest fitting on the card: fewer is faster.'}>
          <span className="mdl-value">{st.ffn_layers === null ? 'Not worked out yet' : `Part of ${st.ffn_layers} of ${st.layers} layers`}</span>
        </SettingRow>
      )}
    </>
  )
}

export function HowPart({ m }: { m: LocalModel }) {
  const e = useLocal((s) => s.list!.engine)
  return (
    <Section title="How it runs here">
      <div className="d-settings">
        <RoomRow m={m} e={e} />
        {m.setup.experts !== null ? <ExpertRows m={m} /> : <DenseRows m={m} />}
      </div>
    </Section>
  )
}
