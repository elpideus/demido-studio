/* Links of the services themselves, pressed in a message: an invite, a channel, a message elsewhere, somebody's number. They
   open here, in Demido, as they open in the service's own app; every other link opens in the browser. Nothing is joined by
   pressing one: what it leads to is shown first. */

export type Leads = { chat: string; msg?: string } | { invite: string } | { person: string } | null

/** Where a link leads within a service, if it is one of its own. */
export function leadsTo(service: string, href: string): Leads {
  let url: URL
  try { url = new URL(href) } catch { return null }
  const web = url.protocol === 'https:' || url.protocol === 'http:', host = url.hostname.replace(/^www\./, ''), [a = '', b = '', c = ''] = url.pathname.split('/').filter(Boolean)
  if (service === 'whatsapp') {
    if (web && host === 'chat.whatsapp.com' && /^\w{8,}$/.test(a)) return { invite: href }
    const number = web && host === 'wa.me' ? a : web && host === 'api.whatsapp.com' && a === 'send' ? url.searchParams.get('phone') ?? '' : ''
    return /^\+?\d{6,15}$/.test(number) ? { person: `+${number.replace('+', '')}` } : null
  }
  if (service === 'discord') {
    if (!web || !['discord.com', 'ptb.discord.com', 'canary.discord.com', 'discordapp.com'].includes(host) || a !== 'channels') return null
    const [, , channel, msg] = url.pathname.split('/').filter(Boolean)
    return b && /^\d+$/.test(channel ?? '') ? { chat: channel!, ...(/^\d+$/.test(msg ?? '') ? { msg } : {}) } : null
  }
  if (service !== 'telegram') return null
  if (url.protocol === 'tg:') return (url.host === 'join' && url.searchParams.has('invite')) || (url.host === 'resolve' && url.searchParams.has('domain')) ? { invite: href } : null
  if (!web || !['t.me', 'telegram.me', 'telegram.dog'].includes(host)) return null
  // A message of a group that is not open to all: only those in it can go there.
  if (a === 'c') return /^\d+$/.test(b) ? { chat: `-100${b}`, ...(/^\d+$/.test(c) ? { msg: c } : {}) } : null
  if (/^\+[\w-]{8,}$/.test(a) || (a === 'joinchat' && b)) return { invite: href }
  // Its other pages (themes, sticker sets, a sharing form, a bot's start) are for its site.
  return /^[a-z]\w{3,31}$/i.test(a) && !/^(joinchat|addstickers|addemoji|addtheme|addlist|share|proxy|socks|setlanguage|boost|giftcode|login|confirmphone|contact)$/i.test(a) && !url.search ? { invite: href } : null
}
