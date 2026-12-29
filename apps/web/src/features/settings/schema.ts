/* Settings are data. A section lists its settings; the Settings screen renders every one of them the same
   way (label, description, control, Details, Changed · Reset) and the search covers all of them.
   A feature adds settings by exporting sections from its index.tsx; it never edits the Settings screen. */
import type { ComponentType } from 'react'

interface Base {
  /** Storage key, for example "markets.candles". */
  id: string
  label: string
  /** One line: what it does. */
  desc: string
  /** The Reference text: when to change it, default, range, cost, trade-off. */
  details?: string
}
/** A setting this window keeps for itself, in this browser. `custom` is a row with a control of its own shape, or with a
    button and no value ("This version"). */
export type SettingDef =
  | (Base & { type: 'switch'; default: boolean })
  | (Base & { type: 'select'; default: string; options: { value: string; label: string }[] })
  | (Base & { type: 'custom'; Control: ComponentType })

export interface SettingsSection {
  id: string
  title: string
  /** One line under the title. */
  lead?: string
  order: number
  /** Its rows, in order. An id alone is a setting the core declares: its words, its kind and its value are the core's.
      Those the core declares for this section and nobody names here come after, in the core's order. */
  settings: (string | SettingDef)[]
}
