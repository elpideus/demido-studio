/* Addresses, the names of tabs, and what went wrong with a page, in plain words. */
import type { TabFacts } from '@/data/browser'

/** A tab with no page in it yet. */
export const blank = (address: string) => !address || address === 'about:blank'
/** The page the browser itself puts where one could not be opened. */
export const broken = (address: string) => address.startsWith('chrome-error:')
export const host = (address: string) => { try { return new URL(address).host.replace(/^www\./, '') } catch { return address } }
/** A tab by its page's title; by its site while that is on its way. */
export const nameOfTab = (t: TabFacts) => {
  const going = t.to ?? t.failed?.address
  if (going && (blank(t.address) || broken(t.address) || t.failed)) return host(going)
  return blank(t.address) ? 'New tab' : t.title || (broken(t.address) ? 'Not opened' : host(t.address))
}

/** An address as a person reads it: without what every address begins with, and its letters as they are written. One that
    would hide something (a space, a sign that is not drawn) stays as it is sent. */
export function readable(address: string): string {
  if (blank(address) || broken(address)) return ''
  const short = address.replace(/^https?:\/\/(www\.)?/, '').replace(/^([^/?#]+)\/$/, '$1')
  try { const said = decodeURI(short); return /[\p{C}\p{Z}]/u.test(said) ? short : said } catch { return short }
}

/** Whether what was typed is an address, by the rule the core has for it (`person_may_go`): anything else is searched for. */
export const isAddress = (typed: string) => typed.includes('://') || (!/\s/.test(typed) && (/[.:]/.test(typed) || /^localhost$/i.test(typed)))

/** Why a page did not open: a line that says what happened, and one that says what it means. `said` is the core's word for
    it, with Chromium's own name of the fault in it. */
export function whyNot(said: string, address: string): { title: string; text: string } {
  const site = blank(address) || broken(address) ? 'The site' : host(address)
  if (/does not go there/.test(said)) return { title: 'This address is not opened here', text: 'It is on this computer or your own network. Demido’s browser goes only to the public internet.' }
  if (/stopped working/.test(said)) return { title: 'The page stopped working', text: 'What was written in it and not sent is gone. It can be loaded again.' }
  if (/not its own/.test(said)) return { title: 'This page wanted to leave its server', text: 'The page of a server in a session may not send the browser to another address.' }
  if (/INTERNET_DISCONNECTED|NETWORK_CHANGED|ADDRESS_UNREACHABLE/.test(said)) return { title: 'No connection', text: 'This computer does not reach the internet now.' }
  if (/CERT_|SSL_/.test(said)) return { title: `The connection to ${site} is not private`, text: 'The site could not prove that it is who it says, so its page was not opened.' }
  if (/TOO_MANY_REDIRECTS/.test(said)) return { title: `${site} goes round in a circle`, text: 'Each of its pages sends the browser on to another. Signing in again may help.' }
  if (/in time|TIMED_OUT/.test(said)) return { title: `${site} did not answer`, text: 'It took too long. It may be busy, or down.' }
  if (/CONNECTION_|EMPTY_RESPONSE|HTTP2|QUIC/.test(said) && !/TUNNEL|PROXY/.test(said)) return { title: `${site} did not answer`, text: 'It ended the connection. It may be down.' }
  if (!said || /TUNNEL|PROXY|NAME_NOT_RESOLVED/.test(said)) return { title: `${site} could not be reached`, text: 'There may be no site at this address, or it is down.' }
  const plain = said.replace(/\s*\(?net::ERR_\w+\)?/g, '').trim()
  return { title: 'The page did not open', text: plain ? `${plain[0].toUpperCase()}${plain.slice(1)}${/[.!?]$/.test(plain) ? '' : '.'}` : 'Try it again in a moment.' }
}

/** What a model does with a page, while it does it. */
const ACTS: Record<string, string> = { open_page: 'opening a page', press: 'pressing', type_text: 'typing', run_script: 'running a script' }
export const doing = (tool: string | null) => ACTS[tool ?? ''] ?? 'using the page'
