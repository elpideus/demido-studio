/* The chat services Demido is in. What each can do beyond its name is asked of the core. */
import { Hash, MessageCircle, Send, type LucideIcon } from 'lucide-react'

export interface Service {
  id: 'whatsapp' | 'telegram' | 'discord'
  name: string
  icon: LucideIcon
  /** It lets a program in by a bot of the person's own. */
  bot: boolean
}

export const SERVICES: Service[] = [
  { id: 'whatsapp', name: 'WhatsApp', icon: MessageCircle, bot: false },
  { id: 'telegram', name: 'Telegram', icon: Send, bot: true },
  { id: 'discord', name: 'Discord', icon: Hash, bot: true },
]
