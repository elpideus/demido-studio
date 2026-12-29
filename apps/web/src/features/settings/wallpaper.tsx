/* Settings, Appearance, Wallpaper (DECISIONS I12, I13): what is behind the desktop's windows. Each choice is drawn as a
   small desktop of its own, in the mode in use; one press uses it. Demido's own, gradients (and one of the person's own
   making), colours (and any colour), the person's pictures (added from a file, dropped here, or from Files), and the
   system's, read by the core from the computer it runs on. */
import { useEffect, useRef, useState } from 'react'
import { Check, ImagePlus, Monitor, Trash2 } from 'lucide-react'
import { setSetting, useSetting } from '@/data/settings'
import { toast } from '@/data/toasts'
import { addPicture, drawn, readWallpapers, removePicture, SETTING, useWallpapers, wallpaperStyle, watchWallpapers, type Drawn } from '@/data/wallpaper'
import { useLook } from '@/desktop/themes'
import { Button, ContextMenu, Glyph, Icon, Segmented, Signal, type MenuEntry } from '@/ui'

type Tab = 'own' | 'gradients' | 'colours' | 'pictures' | 'system'
const tabOf = (v: string): Tab => (v.startsWith('gradient:') ? 'gradients' : v.startsWith('color:') ? 'colours' : v.startsWith('picture:') ? 'pictures' : v === 'system' ? 'system' : 'own')
const mb = (n: number) => (n < 1_000_000 ? `${Math.max(1, Math.round(n / 1000))} kB` : `${(n / 1_000_000).toFixed(1)} MB`)
/** Whether this window is on the computer the core runs on: the system's wallpaper is that computer's. */
const here = ['localhost', '127.0.0.1', '[::1]', '::1'].includes(location.hostname)
const SOURCES: Record<string, string> = { plasma: 'KDE Plasma', gnome: 'GNOME', cinnamon: 'Cinnamon', mate: 'MATE', macos: 'macOS', windows: 'Windows' }

function Mini({ d, picture }: { d: Drawn; picture?: boolean }) {
  return (
    <span className="wpk__mini wp" data-grain={d.grain ? '' : undefined} data-picture={picture ? '' : undefined} aria-hidden="true">
      <span className="wp__paint" style={wallpaperStyle(d)} />
      {/* Two windows and a dock, so that it reads as a desktop. */}
      <span className="wpk__dock" />
      <span className="wpk__win" />
      <span className="wpk__win wpk__win--back" />
    </span>
  )
}

function Card({ d, name, sub, on, onPick, menu, picture }: { d: Drawn; name: string; sub?: string; on: boolean; onPick: () => void; menu?: MenuEntry[]; picture?: boolean }) {
  const card = (
    <button type="button" role="radio" aria-checked={on} className="wpk__card" data-on={on ? '' : undefined} onClick={onPick}>
      <Mini d={d} picture={picture} />
      <span className="wpk__name">{on && <Icon icon={Check} size="sm" />}{name}</span>
      {sub && <span className="wpk__sub">{sub}</span>}
    </button>
  )
  return menu ? <ContextMenu items={menu}>{card}</ContextMenu> : card
}

/** A gradient of the person's own: an angle and two to four colours. */
function OwnGradient({ value, onUse }: { value: string; onUse: (v: string) => void }) {
  const was = value.startsWith('gradient:') && /^gradient:\d/.test(value) ? value.slice(9).split(',') : null
  const [angle, setAngle] = useState(was ? parseInt(was[0], 10) : 135)
  const [stops, setStops] = useState<string[]>(was ? was.slice(1) : ['#2b1055', '#7597de'])
  const v = `gradient:${angle},${stops.join(',')}`
  const d = drawn(v, null, 'fill')
  return (
    <div className="wpk__own">
      <Mini d={d} />
      <div className="wpk__own-controls">
        <label className="wpk__field"><span>Angle</span>
          <input type="range" min={0} max={360} step={5} value={angle} onChange={(e) => setAngle(Number(e.target.value))} aria-label="Angle" />
          <output>{angle}°</output>
        </label>
        <div className="wpk__stops">
          {stops.map((c, i) => (
            <span key={i} className="wpk__stop">
              <input type="color" value={c} aria-label={`Colour ${i + 1}`} onChange={(e) => setStops(stops.map((s, j) => (j === i ? e.target.value : s)))} />
              {stops.length > 2 && <button type="button" className="wpk__stop-x" aria-label={`Without colour ${i + 1}`} onClick={() => setStops(stops.filter((_, j) => j !== i))}>×</button>}
            </span>
          ))}
          {stops.length < 4 && <Button size="sm" variant="ghost" onClick={() => setStops([...stops, stops.at(-1) ?? '#ffffff'])}>Another colour</Button>}
        </div>
        <Button size="sm" variant={value === v ? undefined : 'primary'} disabled={value === v} onClick={() => onUse(v)}>{value === v ? 'In use' : 'Use it'}</Button>
      </div>
    </div>
  )
}

export function WallpaperPicker() {
  const value = useSetting<string>(SETTING, 'theme')
  const fit = useSetting<string>('appearance.wallpaperFit', 'fill')
  const all = useWallpapers((s) => s.all)
  const failed = useWallpapers((s) => s.failed)
  const theme = useLook((s) => s.theme)
  const [tab, setTab] = useState<Tab>(() => tabOf(value))
  const [adding, setAdding] = useState(false)
  const [over, setOver] = useState(false)
  const file = useRef<HTMLInputElement>(null)
  useEffect(() => watchWallpapers(), [])
  const use = (v: string) => setSetting(SETTING, v === 'theme' ? undefined : v)
  const now = drawn(value, all, fit, theme.wallpaper)

  const add = async (files: File[]) => {
    const pictures = files.filter((f) => f.type.startsWith('image/') || /\.(jpe?g|png|webp|avif|gif|bmp)$/i.test(f.name))
    if (!pictures.length) { toast('That is not a picture: a wallpaper is a JPEG, PNG, WebP, AVIF, GIF or BMP.', undefined, 'task-failed'); return }
    setAdding(true)
    try {
      let last = null
      for (const f of pictures) last = await addPicture(f)
      await readWallpapers()
      if (last) use(`picture:${last.id}`)
    } catch (e) {
      toast(`Not added. ${(e as Error).message}`, undefined, 'task-failed')
    } finally {
      setAdding(false)
    }
  }
  const remove = async (id: string, name: string) => {
    try { await removePicture(id); await readWallpapers(); toast(`${name} deleted.`) } catch (e) { toast(`Not deleted. ${(e as Error).message}`, undefined, 'task-failed') }
  }

  if (!all) return <p className="wpk__note">{failed ? "Demido's core is not answering, so the wallpapers cannot be read." : <><Glyph name="task-running" busy /> Reading the wallpapers…</>}</p>
  const sys = all.system
  return (
    <div className="wpk">
      <Segmented label="Kind of wallpaper" value={tab} onChange={setTab} small options={[
        { value: 'own', label: "Demido's own" }, { value: 'gradients', label: 'Gradients' }, { value: 'colours', label: 'Colours' }, { value: 'pictures', label: 'Pictures' }, { value: 'system', label: "The system's" },
      ]} />
      {now.problem && <Signal level="caution">{now.problem} Demido's ground is shown meanwhile.</Signal>}

      {tab === 'own' && (
        <div className="wpk__grid" role="radiogroup" aria-label="Demido's own wallpapers">
          <Card d={drawn('theme', all, fit, theme.wallpaper)} name="As the theme says" sub={theme.wallpaper ? `${theme.name} names one` : `${theme.name}: Demido's ground`} on={value === 'theme'} onPick={() => use('theme')} />
          <Card d={drawn('ground', all, fit)} name="None" sub="Demido's ground" on={value === 'ground'} onPick={() => use('ground')} />
          {all.presets.map((p) => <Card key={p.id} d={drawn(`preset:${p.id}`, all, fit)} name={p.name} on={value === `preset:${p.id}`} onPick={() => use(`preset:${p.id}`)} />)}
        </div>
      )}

      {tab === 'gradients' && (
        <>
          <div className="wpk__grid" role="radiogroup" aria-label="Gradients">
            {all.gradients.map((g) => <Card key={g.id} d={drawn(`gradient:${g.id}`, all, fit)} name={g.name} on={value === `gradient:${g.id}`} onPick={() => use(`gradient:${g.id}`)} />)}
          </div>
          <p className="wpk__label">Your own</p>
          <OwnGradient value={value} onUse={use} />
        </>
      )}

      {tab === 'colours' && (
        <>
          <div className="wpk__grid wpk__grid--small" role="radiogroup" aria-label="Colours">
            {all.colours.map((c) => <Card key={c.id} d={drawn(`color:${c.hex}`, all, fit)} name={c.name} on={value === `color:${c.hex}`} onPick={() => use(`color:${c.hex}`)} />)}
          </div>
          <label className="wpk__any">
            <span>Any colour</span>
            <input type="color" value={value.startsWith('color:') ? value.slice(6) : '#1e1f22'} onChange={(e) => use(`color:${e.target.value.toLowerCase()}`)} aria-label="Any colour" />
          </label>
        </>
      )}

      {tab === 'pictures' && (
        <div className="wpk__drop" data-over={over ? '' : undefined}
          onDragOver={(e) => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); setOver(true) } }}
          onDragLeave={() => setOver(false)}
          onDrop={(e) => { e.preventDefault(); setOver(false); void add([...e.dataTransfer.files]) }}>
          {all.pictures.length ? (
            <div className="wpk__grid" role="radiogroup" aria-label="Your pictures">
              {all.pictures.map((p) => (
                <Card key={p.id} picture d={drawn(`picture:${p.id}`, all, fit)} name={p.name} sub={`${mb(p.size)} · ${p.from}`} on={value === `picture:${p.id}`} onPick={() => use(`picture:${p.id}`)}
                  menu={[{ label: 'Use it', disabled: value === `picture:${p.id}`, onSelect: () => use(`picture:${p.id}`) }, { kind: 'sep' }, { label: 'Delete', danger: true, lead: <Icon icon={Trash2} size="sm" />, onSelect: () => void remove(p.id, p.name) }]} />
              ))}
            </div>
          ) : <p className="wpk__note">No pictures yet. Add one, drop one here, or right-click a picture in Files and choose “Use as the wallpaper”.</p>}
          <div className="wpk__acts">
            <input ref={file} type="file" accept="image/jpeg,image/png,image/webp,image/avif,image/gif,image/bmp" multiple hidden onChange={(e) => { const f = [...(e.target.files ?? [])]; e.target.value = ''; if (f.length) void add(f) }} />
            <Button size="sm" disabled={adding} onClick={() => file.current?.click()}>{adding ? <Glyph name="task-running" busy /> : <Icon icon={ImagePlus} size="sm" />}Add a picture</Button>
            {value.startsWith('picture:') && <span className="wpk__note">How it fits is the next setting.</span>}
          </div>
        </div>
      )}

      {tab === 'system' && (
        <div className="wpk__grid" role="radiogroup" aria-label="The system's wallpaper">
          <Card d={drawn('system', all, fit)} picture name={sys.found ? (sys.colour ? "The system's colour" : "The system's wallpaper") : 'Not available'}
            sub={sys.found ? `${SOURCES[sys.source ?? ''] ?? 'This computer'}${sys.has_dark ? ', with its dark one' : ''}${here ? '' : ': the computer Demido runs on'}` : (sys.why ?? '')}
            on={value === 'system'} onPick={() => use('system')} />
          <p className="wpk__note wpk__note--side">
            <Icon icon={Monitor} size="sm" />{' '}
            {here ? 'Read from this computer, and followed when it changes (Demido looks again every minute, and when you come back to it).' : 'This window is on another computer than Demido: the wallpaper is the one of the computer Demido runs on.'}
            {sys.found && !sys.shown_by_browsers && ` ${sys.why}`}
          </p>
        </div>
      )}
    </div>
  )
}
