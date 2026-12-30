/* What is written in the box, and what the service is given of it: formatting beside Telegram's words, and names that
   stand for people, roles, channels and emoji; and back again, when a sent message is changed. */
import { describe, expect, it } from 'vitest'
import { fromMarks, naming, NO_PICKS, pickOf, toMarks, unwire, wire, type Pick } from '@/features/messages/marks'

const kinds = (said: string) => fromMarks(said).entities.map((e) => `${e.kind} ${fromMarks(said).text.slice(e.offset, e.offset + e.length)}`)

describe("Telegram's formatting", () => {
  it('goes beside the words, and the marks are taken out of them', () => {
    expect(fromMarks('Meet at **seven**, __please__').text).toBe('Meet at seven, please')
    expect(kinds('Meet at **seven**, __please__')).toEqual(['bold seven', 'italic please'])
    expect(kinds('~~no~~ ||yes|| `code` <u>under</u>')).toEqual(['strike no', 'spoiler yes', 'code code', 'underline under'])
  })
  it('counts its places as Telegram does, also after an emoji', () => {
    const { text, entities } = fromMarks('🐦 **heron**')
    expect(text).toBe('🐦 heron')
    expect(entities[0]).toMatchObject({ kind: 'bold', offset: 3, length: 5 })
  })
  it('leaves alone what is no mark: a lone star, a name with underlines, what is code', () => {
    expect(fromMarks('2 ** 3 and a__b').entities).toEqual([])
    expect(fromMarks('2 ** 3 and a__b').text).toBe('2 ** 3 and a__b')
    expect(kinds('`**not bold**`')).toEqual(['code **not bold**'])
  })
  it('puts an address behind words, and only one of the web', () => {
    expect(fromMarks('[tides](https://example.org/tides)').entities[0]).toMatchObject({ kind: 'link', url: 'https://example.org/tides' })
    expect(fromMarks('[tides](javascript:alert(1))').entities.some((e) => e.kind === 'link')).toBe(false)
  })
  it('comes back as it was written, to be changed', () => {
    for (const said of ['Meet at **seven**, __please__', '~~no~~ and ||yes||', 'See [tides](https://example.org/tides)', '```\nlet a = 1\n```']) {
      const { text, entities } = fromMarks(said)
      expect(toMarks(text, entities).text).toBe(said)
    }
  })
})

describe('somebody who is named', () => {
  const mary: Pick = { at: '@Mary', id: '15550003@s.whatsapp.net', kind: 'person' }
  it('is their number to WhatsApp, their code to Discord, and a place in the words to Telegram', () => {
    expect(wire('whatsapp', 'Ask @Mary now', [mary])).toEqual({ text: 'Ask @15550003 now', mentions: ['15550003@s.whatsapp.net'] })
    expect(wire('discord', 'Ask @Mary in #photos :heron:', [{ at: '@Mary', id: '21', kind: 'person' }, { at: '#photos', id: '2005', kind: 'channel' }, { at: ':heron:', id: '9001', kind: 'emoji' }])).toEqual({ text: 'Ask <@21> in <#2005> <:heron:9001>', mentions: ['21'] })
    expect(wire('telegram', 'Ask **@Mary** now', [{ at: '@Mary', id: '301', kind: 'person' }])).toEqual({ text: 'Ask Mary now', entities: expect.arrayContaining([expect.objectContaining({ kind: 'mention', offset: 4, length: 4, id: '301' }), expect.objectContaining({ kind: 'bold', offset: 4, length: 4 })]) })
  })
  it('is nobody when the name was only typed, or was taken out of the words again', () => {
    expect(wire('whatsapp', 'Ask @Mary now', NO_PICKS)).toEqual({ text: 'Ask @Mary now' })
    expect(wire('whatsapp', 'Never mind', [mary])).toEqual({ text: 'Never mind' })
    expect(wire('whatsapp', 'Ask @Maryland', [mary]).mentions).toBeUndefined()
  })
  it('is never taken for another of the same name', () => {
    const other = pickOf([mary], '@', 'Mary', { id: '15550077@s.whatsapp.net', kind: 'person' })
    expect(other.at).not.toBe('@Mary')
    expect(wire('whatsapp', `@Mary and ${other.at}`, [mary, other]).mentions).toEqual([mary.id, other.id])
  })
  it('comes back by name when the message is changed, and goes out the same', () => {
    const sent = { text: 'Ask <@21> in <#2005> <:heron:9001> <@&201>', extra: { mentions: ['21', '&201'] } }
    const back = unwire('discord', sent.text, sent.extra, (id) => ({ 21: 'Mary', 2005: '#photos', '&201': 'Wardens' } as Record<string, string>)[id])
    expect(back.text).toBe('Ask @Mary in #photos :heron: @Wardens')
    expect(wire('discord', back.text, back.picks)).toEqual({ text: sent.text, mentions: sent.extra.mentions })
  })
})

describe('a name that is being typed', () => {
  it('begins at its sign, and not within a word or an address', () => {
    expect(naming('Ask @Ma', 7)).toEqual({ sign: '@', from: 4, q: 'Ma' })
    expect(naming('me@ma', 5)).toBeNull()
    expect(naming('#pho', 4, '@#')).toMatchObject({ sign: '#', q: 'pho' })
    expect(naming('#pho', 4)).toBeNull()
  })
})
