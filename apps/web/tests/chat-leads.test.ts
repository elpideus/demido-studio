/* Which links of a message open inside Demido, and which are links like any other. */
import { describe, expect, it } from 'vitest'
import { leadsTo } from '@/features/messages/leads'

describe('a link of the service itself', () => {
  it('leads to a Discord channel or message', () => {
    expect(leadsTo('discord', 'https://discord.com/channels/1001/2001/900')).toEqual({ chat: '2001', msg: '900' })
    expect(leadsTo('discord', 'https://ptb.discord.com/channels/@me/55')).toEqual({ chat: '55' })
    expect(leadsTo('discord', 'https://discord.com/download')).toBeNull()
  })
  it('leads to an invite, a group’s message, or an open channel of Telegram', () => {
    expect(leadsTo('telegram', 'https://t.me/+AbCdEf_12-3x')).toEqual({ invite: 'https://t.me/+AbCdEf_12-3x' })
    expect(leadsTo('telegram', 'https://t.me/c/1234567/88')).toEqual({ chat: '-1001234567', msg: '88' })
    expect(leadsTo('telegram', 'https://t.me/tide_tables')).toEqual({ invite: 'https://t.me/tide_tables' })
    for (const other of ['https://t.me/addstickers/Herons', 'https://t.me/heronbot?start=1', 'https://t.me/share/url?url=x', 'https://telegram.org/faq']) expect(leadsTo('telegram', other), other).toBeNull()
  })
  it('leads to a WhatsApp group’s invite or a number', () => {
    expect(leadsTo('whatsapp', 'https://chat.whatsapp.com/HERONWATCH')).toEqual({ invite: 'https://chat.whatsapp.com/HERONWATCH' })
    expect(leadsTo('whatsapp', 'https://wa.me/15550001?text=Hello')).toEqual({ person: '+15550001' })
    expect(leadsTo('whatsapp', 'https://wa.me/message/ABC')).toBeNull()
  })
  it('is nothing in another service, nor when only its name looks like one', () => {
    expect(leadsTo('whatsapp', 'https://t.me/+AbCdEf_12-3x')).toBeNull()
    expect(leadsTo('telegram', 'https://not-t.me.example.org/tide_tables')).toBeNull()
    expect(leadsTo('discord', 'https://discord.com.example.org/channels/1/2/3')).toBeNull()
    expect(leadsTo('discord', 'javascript:alert(1)')).toBeNull()
  })
})
