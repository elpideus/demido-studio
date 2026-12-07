/* An emoji picker as a chat app has one: recently used first, then every emoji by category, a search by name, and
   skin tones. frimousse (MIT) draws the list; its data is emojibase's (MIT), served from Demido's own files
   (vite.config.ts), so the picker asks nothing of the internet. */
import { useState, type ReactNode } from 'react'
import { Popover as BasePopover } from '@base-ui/react/popover'
import { EmojiPicker } from 'frimousse'
import { useLayer } from './index'

const KEPT = 'demido.emoji.recent'
const recentOnes = (): string[] => {
  try {
    return JSON.parse(localStorage.getItem(KEPT) ?? '[]') as string[]
  } catch {
    return []
  }
}
const remember = (emoji: string) => {
  try {
    localStorage.setItem(KEPT, JSON.stringify([emoji, ...recentOnes().filter((e) => e !== emoji)].slice(0, 24)))
  } catch {
    /* a private window keeps none */
  }
}

/** The picker itself. `onPick` gets the emoji as text. */
export function EmojiPanel({ onPick }: { onPick: (emoji: string) => void }) {
  const [recent, setRecent] = useState(recentOnes)
  const pick = (emoji: string) => {
    remember(emoji)
    setRecent(recentOnes())
    onPick(emoji)
  }
  return (
    <EmojiPicker.Root className="emoji" columns={9} emojibaseUrl={new URL('./emojibase', document.baseURI).href.replace(/\/$/, '')} onEmojiSelect={({ emoji }) => pick(emoji)}>
      <EmojiPicker.Search className="d-input emoji__search" placeholder="Search emoji" autoFocus />
      {recent.length > 0 && (
        <div className="emoji__recent" aria-label="Recently used">
          {recent.slice(0, 9).map((e) => <button key={e} type="button" className="emoji__emoji" onClick={() => pick(e)}>{e}</button>)}
        </div>
      )}
      <EmojiPicker.Viewport className="emoji__viewport">
        <EmojiPicker.Loading className="emoji__note">Loading…</EmojiPicker.Loading>
        <EmojiPicker.Empty className="emoji__note">No emoji found.</EmojiPicker.Empty>
        <EmojiPicker.List
          className="emoji__list"
          components={{
            CategoryHeader: ({ category, ...props }) => <div {...props} className="emoji__cat">{category.label}</div>,
            Row: ({ children, ...props }) => <div {...props} className="emoji__row">{children}</div>,
            Emoji: ({ emoji, ...props }) => <button {...props} className="emoji__emoji" data-active={emoji.isActive ? '' : undefined}>{emoji.emoji}</button>,
          }}
        />
      </EmojiPicker.Viewport>
      <div className="emoji__foot">
        <EmojiPicker.ActiveEmoji>{({ emoji }) => <span className="emoji__active">{emoji ? <><span>{emoji.emoji}</span>{emoji.label}</> : 'Pick an emoji'}</span>}</EmojiPicker.ActiveEmoji>
        <EmojiPicker.SkinToneSelector className="emoji__tone" aria-label="Skin tone" />
      </div>
    </EmojiPicker.Root>
  )
}

/** The picker, opened by a button: stays open to pick several, closes on Escape or outside. */
export function EmojiButton({ trigger, onPick, side = 'top' }: { trigger: ReactNode; onPick: (emoji: string) => void; side?: 'top' | 'bottom' }) {
  const layer = useLayer()
  return (
    <BasePopover.Root>
      <BasePopover.Trigger className="d-button d-button--ghost d-button--sm d-button--icon" aria-label="Emoji">{trigger}</BasePopover.Trigger>
      <BasePopover.Portal container={layer}>
        <BasePopover.Positioner side={side} align="start" sideOffset={8} className="app-layer">
          <BasePopover.Popup className="d-menu app-pop emoji__pop">
            <EmojiPanel onPick={onPick} />
          </BasePopover.Popup>
        </BasePopover.Positioner>
      </BasePopover.Portal>
    </BasePopover.Root>
  )
}

/** A reaction: six at hand, and every emoji behind "+". */
export function ReactionButton({ trigger, chosen, onPick, align = 'start' }: { trigger: ReactNode; chosen?: string; onPick: (emoji: string) => void; align?: 'start' | 'end' }) {
  const layer = useLayer()
  const [open, setOpen] = useState(false)
  const [all, setAll] = useState(false)
  const pick = (e: string) => {
    onPick(e)
    setOpen(false)
    setAll(false)
  }
  return (
    <BasePopover.Root open={open} onOpenChange={(o) => { setOpen(o); if (!o) setAll(false) }}>
      <BasePopover.Trigger className="wa__action" aria-label="React">{trigger}</BasePopover.Trigger>
      <BasePopover.Portal container={layer}>
        <BasePopover.Positioner side="top" align={align} sideOffset={6} className="app-layer">
          <BasePopover.Popup className={`d-menu app-pop ${all ? 'emoji__pop' : 'emoji__quick'}`}>
            {all ? (
              <EmojiPanel onPick={pick} />
            ) : (
              <div className="emoji__quick-row">
                {['👍', '❤️', '😂', '😮', '😢', '🙏'].map((e) => <button key={e} type="button" className="emoji__emoji" data-active={chosen === e ? '' : undefined} onClick={() => pick(e)}>{e}</button>)}
                <button type="button" className="emoji__emoji emoji__more" aria-label="Every emoji" onClick={() => setAll(true)}>+</button>
              </div>
            )}
          </BasePopover.Popup>
        </BasePopover.Positioner>
      </BasePopover.Portal>
    </BasePopover.Root>
  )
}
