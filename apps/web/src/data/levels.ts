/* How much a model may do before it asks: the four levels, said the same wherever one is chosen or shown. One shield each, so
   the level reads from its sign alone: whole, half, deciding, off. */
import type { LucideIcon } from 'lucide-react'
import { ShieldCheck, ShieldEllipsis, ShieldHalf, ShieldOff } from 'lucide-react'
import type { Level } from './real-sessions'

/** `hint`: beside its name in a menu. `text`: what it means, where there is room to say it. */
export const LEVELS: Record<Level, { label: string; hint: string; text: string; icon: LucideIcon }> = {
  cautious: { label: 'Cautious', icon: ShieldCheck, hint: 'Asks before every tool', text: 'Asks you before every use of a tool that reaches the folder or the internet, reading included.' },
  balanced: { label: 'Balanced', icon: ShieldHalf, hint: 'Asks before programs', text: 'Reads and changes files in the folder without asking: a change can be undone. Asks before every program, before an address the model wrote itself, and, once the session read the internet, before a change to a file.' },
  smart: { label: 'Smart', icon: ShieldEllipsis, hint: 'The model decides', text: 'The model decides when to ask you, wherever Balanced would ask. A page or a file can talk a small model into going ahead; the folder, the sandbox and Undo hold as at Balanced.' },
  autonomous: { label: 'Autonomous', icon: ShieldOff, hint: 'Hardly ever asks', text: 'Goes ahead without asking, and sends mail and chat messages too. Asks only before what reaches further than this session: a change to Demido itself, or to a file that other programs obey. A page or a message it read can talk it into writing to someone, or into sending what it has read anywhere.' },
}
