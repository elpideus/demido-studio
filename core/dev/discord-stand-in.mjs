#!/usr/bin/env node
// A stand-in for Discord as a person's account sees it, for trying the window with no real account (DECISIONS G36,
// G37, G48, G64): `GET /api/users/@me`, a channel's messages (by pages, around one, after one), sending (words, a file,
// an answer, a poll, one sent on), changing and deleting, reactions, pins, votes, search, a forum's posts and a channel's
// threads, muting, reading, opening a direct message, pictures of servers, people and emoji; and a Gateway (`/gateway`)
// whose READY gives direct messages, a group, and servers in folders with groups of channels, a forum, roles, emoji, a
// channel the person may not write in and one they may not see, what was read and what is muted; which answers the member
// list's ops (35: the recent members, 8: by name, with presences). Its token is "person-token".
//
// It keeps one message for a nonce, goes on with a session (Resume, with what was said meanwhile), and breaks when asked
// to: `POST /stand-in/drop` (every connection to the Gateway ends), `/stand-in/refuse` (they are closed as for a token
// that is no longer valid), `/stand-in/lose?n=3` (the next 3 messages sent arrive, and their answers do not),
// `/stand-in/say?text=…&n=1&in=dm-1` (Charles writes, n times; `{me}` in the text names the person).
//
// It has a bot too, `heron_bot` (its token is "bot-token"), with a Gateway session of its own: `POST /stand-in/tell?text=…
// &who=2` (someone writes to it), `/stand-in/heard` (what it answered), `/stand-in/drop-bot`, `/stand-in/refuse-bot`.
//
//   node core/dev/discord-stand-in.mjs 8462
//   DEMIDO_DEV_DISCORD=http://127.0.0.1:8462 core/target/debug/demido serve …   (development builds only)
import { createServer } from 'node:http'
import { createHash } from 'node:crypto'
import { deflateSync, crc32 } from 'node:zlib'

const port = Number(process.argv[2] ?? 8462)
const here = `http://127.0.0.1:${port}`
const MINUTE = 60_000, DAY = 1440 * MINUTE

// ── pictures: a few colours in a grid, by a number, as PNG ──
function png(w, h, at) {
  const rows = Buffer.alloc((w * 3 + 1) * h)
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) rows.set(at(x / w, y / h), y * (w * 3 + 1) + 1 + x * 3)
  const part = (kind, data) => {
    const body = Buffer.concat([Buffer.from(kind), data])
    const out = Buffer.alloc(body.length + 8)
    out.writeUInt32BE(data.length, 0); body.copy(out, 4); out.writeUInt32BE(crc32(body), body.length + 4)
    return out
  }
  const head = Buffer.alloc(13)
  head.writeUInt32BE(w, 0); head.writeUInt32BE(h, 4); head.set([8, 2, 0, 0, 0], 8)
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), part('IHDR', head), part('IDAT', deflateSync(rows)), part('IEND', Buffer.alloc(0))])
}
const number = (s) => [...String(s)].reduce((n, c) => (n * 31 + c.charCodeAt(0)) >>> 0, 7)
const COLOURS = [[63, 124, 172], [92, 141, 98], [196, 132, 71], [141, 98, 156], [190, 92, 88], [72, 146, 146], [120, 120, 90]]
const paint = (seed, w, h) => {
  const n = number(seed), a = COLOURS[n % 7], b = COLOURS[(n >>> 3) % 7].map((v) => Math.min(255, v + 60))
  // A sky, a hill and a sun: enough to tell one from another.
  return png(w, h, (x, y) => {
    const hill = 0.55 + 0.16 * Math.sin(x * 5 + (n % 9)) + 0.05 * Math.sin(x * 17)
    const sun = (x - 0.25 - (n % 5) / 10) ** 2 + ((y - 0.28) * (h / w)) ** 2 < 0.012
    return sun ? [250, 224, 150] : y > hill ? a : b.map((v, i) => Math.round(v * (1 - y * 0.25) + a[i] * y * 0.25))
  })
}

// ── people ──
const NAMES = ['Mary', 'Percy', 'Charles', 'Grace', 'Alan', 'Edsger', 'Barbara', 'Ken', 'Dennis', 'Frances', 'Margaret', 'Linus', 'Radia', 'Hedy', 'Annie', 'Katherine', 'Dorothy', 'Mae', 'Ida', 'Sophie', 'Emmy', 'Rosalind', 'Lise', 'Vera', 'Chien', 'Tim', 'Vint', 'Bob', 'Joan', 'Evelyn']
const WARDENS = '201', FANS = '202'
const members = NAMES.map((n, i) => ({
  user: { id: String(110 + i), username: n.toLowerCase(), global_name: n, avatar: i % 3 === 2 ? null : `face${i}`, ...(i === 29 ? { bot: true, username: 'heronbot', global_name: 'Heron Bot' } : {}) },
  nick: i === 0 ? 'Warden Mary' : null,
  roles: i < 3 ? [WARDENS] : i < 8 ? [FANS] : [],
  joined_at: new Date(Date.UTC(2026, 0, 1 + i)).toISOString(),
}))
const status = (i) => (i % 4 === 0 ? 'online' : i % 4 === 1 ? 'idle' : i % 7 === 2 ? 'dnd' : 'offline')
const presences = members.map((m, i) => ({ user: { id: m.user.id }, status: status(i) })).filter((p) => p.status !== 'offline')
const ada = { id: '7', username: 'ada', global_name: 'Ada', avatar: null, premium_type: 0 }
const [mary, percy, charles, grace, alan, edsger] = members.map((m) => m.user)
const herons = members[29].user
/** The person's friends (1), whom they blocked (2), who asks to be one (3), and whom they asked (4). */
const relationships = [[mary, 1], [percy, 1], [charles, 1, 'Charlie from the hide'], [grace, 1], [edsger, 1], [members[9].user, 1], [members[12].user, 3], [members[14].user, 3], [members[16].user, 4], [members[20].user, 2]]
  .map(([user, type, nickname]) => ({ id: user.id, type, nickname: nickname ?? null, user }))
const HERON = '<:heron:9001>', SPLASH = '<a:splash:9002>'

// ── messages ──
let count = 0
// An id as Discord makes them: its time, counted from the first second of 2015, then a number.
const idAt = (ms) => String((BigInt(Math.floor(ms) - 1420070400000) << 22n) + BigInt(count++ % 4096))
const named = (text) => [...members.map((m) => m.user), ada].filter((u) => new RegExp(`<@!?${u.id}>`).test(text ?? ''))
const msg = (channel, author, content, minutes, more = {}) => {
  const at = Date.now() - minutes * MINUTE
  return {
    id: idAt(at), channel_id: channel, author, content, timestamp: new Date(at).toISOString(), type: 0, mentions: named(content), mention_roles: [...(content ?? '').matchAll(/<@&(\d+)>/g)].map((m) => m[1]),
    mention_everyone: /@everyone|@here/.test(content ?? ''), attachments: [], embeds: [], reactions: [], ...more,
  }
}
const answer = (to) => ({ type: 19, message_reference: { channel_id: to.channel_id, message_id: to.id }, referenced_message: to })
const photo = (name, w, h) => ({ id: idAt(Date.now()), filename: `${name}.png`, size: 48_000, content_type: 'image/png', width: w, height: h, url: `${here}/attachments/${name}-${w}x${h}.png`, proxy_url: `${here}/attachments/${name}-${w}x${h}.png` })
const history = {}
const put = (...all) => { for (const m of all) (history[m.channel_id] ??= []).push(m); return all[0] }

put(msg('dm-1', charles, 'Tea at four?', 30), msg('dm-1', ada, 'Yes, at four.', 25))
put(msg('dm-2', grace, 'The tide table for next week is in the shed.', 2 * 1440), msg('dm-2', ada, 'Thank you!', 2 * 1440 - 5))
put(msg('dm-3', percy, 'Who brings the scope on Saturday?', 300), msg('dm-3', mary, `<@7> has the good one ${HERON}`, 290))

// The main channel: a month of talk, so that an answer can lead to something old.
const TALK = ['Two on the island this morning.', 'The reeds are very low this year.', 'Has anyone seen the grey one since Sunday?', 'I left the logbook in the hide.', 'Fog until ten, then clear.', 'The gate squeaks again.', 'Counting starts at seven.', 'Bring the long lens, the light is good.', 'Three nests in the alders, all quiet.', 'The path by the weir is under water.']
/** The channels and groups, by number as Discord's are. */
const CH = { gen: '2001', rules: '2002', news: '2003', sightings: '2004', photos: '2005', secret: '2006', talk: '2007', night: '2008', info: '2010', field: '2011', voice: '2012', makers: '2101', choir: '2201', sounds: '2301' }
const old = put(msg(CH.gen, mary, 'Welcome to Heron Watch. Sightings go in this channel, and photos in their own.', 31 * 1440))
for (let i = 0; i < 260; i++) put(msg(CH.gen, members[i % 9].user, TALK[(i * 7) % TALK.length], 30 * 1440 - i * 150))
put(
  msg(CH.gen, alan, 'A grey heron by the north pond this morning.', 300, { reactions: [{ emoji: { id: '9001', name: 'heron' }, count: 3, me: false }, { emoji: { id: null, name: '👍' }, count: 2, me: true }] }),
  msg(CH.gen, percy, 'Photos, please!', 290),
  msg(CH.gen, grace, 'Here they are, from the hide.', 280, { attachments: [photo('hide-1', 900, 600), photo('hide-2', 600, 900), photo('hide-3', 800, 600)] }),
  msg(CH.gen, edsger, 'So this is still the right place for them?', 270, answer(old)),
  msg(CH.gen, herons, '', 240, { embeds: [{ type: 'rich', title: 'Water level', description: '**0.42 m** at the north pond, falling.', color: 0x3498db, url: 'https://example.org/water', fields: [{ name: 'Yesterday', value: '0.47 m', inline: true }, { name: 'Last week', value: '0.61 m', inline: true }], footer: { text: 'Measured every hour' }, image: { url: 'https://example.org/level.png', proxy_url: `${here}/attachments/level-900x360.png` } }] }),
)
const day = put(msg(CH.gen, mary, 'Which day for the count?', 200, {
  poll: { question: { text: 'Which day for the count?' }, allow_multiselect: false, expiry: new Date(Date.now() + DAY).toISOString(), answers: ['Saturday', 'Sunday', 'Neither'].map((text, i) => ({ answer_id: i + 1, poll_media: { text } })), results: { is_finalized: false, answer_counts: [{ id: 1, count: 6, me_voted: false }, { id: 2, count: 2, me_voted: false }] } },
}))
day.content = ''
put(
  msg(CH.gen, percy, `<@&${WARDENS}> the south gate is open, and nobody is there. ${SPLASH}`, 120),
  // Somebody the person blocked: folded away.
  msg(CH.gen, members[20].user, 'You are all counting it wrong.', 100),
  msg(CH.gen, members[20].user, 'As I have said before.', 99),
  msg(CH.gen, charles, `<@7> could you look at the scope before Saturday? <#${CH.photos}> has a picture of it.`, 60),
  msg(CH.gen, alan, 'Someone wrote this well:', 40, { message_reference: { type: 1, channel_id: CH.photos, message_id: '1' }, message_snapshots: [{ message: { content: 'Herons stand still so that the fish forget them.', attachments: [], embeds: [], timestamp: new Date().toISOString() } }] }),
)
put(msg(CH.photos, grace, 'First light', 900, { attachments: [photo('light', 1200, 700)] }), msg(CH.photos, alan, 'https://example.org/lenses', 880, { embeds: [{ type: 'link', url: 'https://example.org/lenses', title: 'Lenses for the marsh', description: 'What to carry, and what to leave at home.', provider: { name: 'Example' } }] }))
put(msg(CH.rules, mary, '1. Keep your voice down near the nests.\n2. Dogs on a lead.\n3. Shut the gate.', 60 * 1440))
put(msg(CH.news, mary, '@everyone The count is on Saturday at seven. Meet at the north gate.', 1440))
put(msg(CH.makers, members[12].user, 'The soldering iron is back.', 90), msg(CH.makers, members[13].user, 'Thank you!', 80))
put(msg(CH.choir, members[15].user, 'Rehearsal moved to Thursday.', 500))
put(msg(CH.sounds, members[20].user, 'New recordings from the estuary are up.', 5000))

// ── servers ──
const VIEW = 1n << 10n, SEND = 1n << 11n, THREADS = (1n << 35n) | (1n << 38n), HISTORY = 1n << 16n, REACT = 1n << 6n
const usual = String(VIEW | SEND | THREADS | HISTORY | REACT)
const deny = (server, bits) => [{ id: server, type: 0, allow: '0', deny: String(bits) }]
const TAGS = [{ id: '301', name: 'Grey heron', emoji_name: '🪶' }, { id: '302', name: 'Nest', emoji_name: '🪺' }, { id: '303', name: 'Needs a second look', emoji_id: '9001', emoji_name: 'heron' }, { id: '304', name: 'Confirmed', moderated: true }]
const thread = (id, parent, name, by, minutes, more = {}) => ({
  id, type: 11, guild_id: '1001', parent_id: parent, name, owner_id: by.id, message_count: (history[id]?.length ?? 1) - 1, last_message_id: history[id]?.at(-1)?.id,
  thread_metadata: { archived: false, locked: false, auto_archive_duration: 4320, archive_timestamp: new Date(Date.now() - minutes * MINUTE).toISOString() }, applied_tags: [], flags: 0, ...more,
})
const threads = []
const post = (parent, name, by, minutes, words, tags, more) => {
  const id = idAt(Date.now() - minutes * MINUTE)
  // The first message of a post has the post's own id.
  put({ ...msg(id, by, words[0], minutes), id })
  words.slice(1).forEach((w, i) => put(msg(id, members[(i + 3) % 9].user, w, minutes - 10 - i * 5)))
  threads.push(thread(id, parent, name, by, minutes, { applied_tags: tags, ...more }))
  return id
}
post(CH.sightings, 'How to report a sighting', mary, 50 * 1440, ['Say where, when, how many, and what they did. A photo helps.'], [], { flags: 2 })
const pond = post(CH.sightings, 'Pair at the north pond', grace, 700, ['Two adults, standing apart. One caught an eel.', 'Lovely. The same two as last week?', 'I think so: one has a dark crest.', `<@7> you saw them on Monday, did you not?`], ['301', '303'])
post(CH.sightings, 'Three nests in the alders', alan, 3 * 1440, ['Seen from the weir with the scope. All three with birds on them.', 'Marked on the map.'], ['302', '304'])
post(CH.sightings, 'Something white by the sluice', edsger, 9 * 1440, ['Too far to tell. An egret, perhaps?'], ['303'])
for (let i = 0; i < 30; i++) post(CH.sightings, `Count of ${i + 1} ${['January', 'February', 'March'][i % 3]}`, members[i % 9].user, (12 + i) * 1440, [`${(i * 3) % 7 + 2} herons, one egret.`], i % 2 ? ['301'] : [])
threads.at(-1).thread_metadata.archived = true
const begun = history[CH.gen].find((m) => m.content.startsWith('A grey heron by'))
put({ ...msg(begun.id, percy, 'Which pond is that, the one with the bench?', 270) }, msg(begun.id, alan, 'Yes, that one.', 260))
begun.thread = thread(begun.id, CH.gen, 'The heron by the north pond', alan, 270)
begun.flags = 32
threads.push(begun.thread)

const guild = (id, name, more) => ({ id, name, icon: `icon${id}`, owner_id: '110', member_count: members.length, emojis: [], threads: [], voice_states: [], presences: [], members: [{ user: ada, roles: [] }], ...more })
const roles = (id, more = []) => [{ id, name: '@everyone', position: 0, permissions: usual }, ...more]
const channel = (id, type, name, position, more = {}) => ({ id, type, name, position, last_message_id: history[id]?.at(-1)?.id, ...more })
const joined = new Set([pond])
const guilds = [
  guild('1002', 'Marsh Makers', { roles: roles('1002'), icon: null, channels: [channel('2100', 4, 'Workshop', 0), channel(CH.makers, 0, 'bench', 0, { parent_id: '2100' }), channel('2102', 0, 'tools', 1, { parent_id: '2100' }), channel('2103', 2, 'Workshop', 2, { parent_id: '2100' })] }),
  guild('1001', 'Heron Watch', {
    roles: roles('1001', [
      { id: WARDENS, name: 'Wardens', position: 2, hoist: true, color: 0x3498db, permissions: '268435456', mentionable: true },
      { id: FANS, name: 'Fans', position: 1, hoist: false, color: 0xf1c40f, permissions: '0', mentionable: false },
    ]),
    emojis: [{ id: '9001', name: 'heron', animated: false, available: true, roles: [] }, { id: '9002', name: 'splash', animated: true, available: true, roles: [] }, { id: '9003', name: 'egret', animated: false, available: true, roles: [] }, { id: '9004', name: 'reeds', animated: false, available: true, roles: [] }],
    channels: [
      channel(CH.gen, 0, 'general', 0, { topic: 'Sightings, plans and small talk.' }),
      channel(CH.info, 4, 'Read first', 1), channel(CH.rules, 0, 'rules', 0, { parent_id: CH.info, permission_overwrites: deny('1001', SEND) }), channel(CH.news, 5, 'news', 1, { parent_id: CH.info, permission_overwrites: deny('1001', SEND) }),
      channel(CH.field, 4, 'In the field', 2), channel(CH.sightings, 15, 'sightings', 0, { parent_id: CH.field, topic: 'One post for each sighting. Say where and when.', available_tags: TAGS, last_message_id: threads[1].id }), channel(CH.photos, 0, 'photos', 1, { parent_id: CH.field }),
      channel(CH.secret, 0, 'nest-places', 2, { parent_id: CH.field, permission_overwrites: deny('1001', VIEW) }),
      channel(CH.voice, 4, 'Voice', 3), channel(CH.talk, 2, 'Talk', 0, { parent_id: CH.voice }), channel(CH.night, 2, 'Night watch', 1, { parent_id: CH.voice }),
    ],
    voice_states: [{ user_id: '111', channel_id: CH.talk, member: members[1] }],
    presences,
  }),
  guild('1003', 'Linden Row Choir', { roles: roles('1003'), channels: [channel(CH.choir, 0, 'general', 0), channel('2202', 0, 'scores', 1)] }),
  guild('1004', 'Field Recordings', { roles: roles('1004'), channels: [channel(CH.sounds, 0, 'general', 0)] }),
]
const read = {
  'dm-1': { last: history['dm-1'].at(-1).id, count: 0 }, 'dm-2': { last: history['dm-2'].at(-1).id, count: 0 }, 'dm-3': { last: history['dm-3'][0].id, count: 1 },
  [CH.gen]: { last: history[CH.gen].at(-4).id, count: 1 }, [CH.photos]: { last: history[CH.photos].at(-1).id, count: 0 }, [CH.rules]: { last: history[CH.rules].at(-1).id, count: 0 },
  [CH.news]: { last: '1', count: 1 }, [CH.makers]: { last: '1', count: 0 }, [CH.choir]: { last: '1', count: 0 }, [CH.sounds]: { last: history[CH.sounds].at(-1).id, count: 0 }, [pond]: { last: '1', count: 1 },
}
const settings = [
  { guild_id: null, channel_overrides: [], muted: false }, { guild_id: '1001', channel_overrides: [], muted: false, suppress_everyone: false, suppress_roles: false },
  { guild_id: '1002', channel_overrides: [], muted: false }, { guild_id: '1003', channel_overrides: [], muted: true, mute_config: { end_time: null, selected_time_window: -1 } },
]
const chats = [
  { id: 'dm-1', type: 1, recipients: [charles] }, { id: 'dm-2', type: 1, recipients: [grace] }, { id: 'dm-3', type: 3, name: 'Saturday count', icon: null, recipients: [percy, mary] },
]
const pins = { [CH.gen]: [old] }
const wholeOf = (ch) => chats.find((c) => c.id === ch) ?? threads.find((t) => t.id === ch) ?? guilds.flatMap((g) => g.channels).find((c) => c.id === ch)
const serverOf = (ch) => guilds.find((g) => g.channels.some((c) => c.id === ch || threads.some((t) => t.id === ch && t.parent_id === c.id)))?.id

const nonces = new Map()
const sorted = (ch) => [...(history[ch] ?? [])].sort((a, b) => (BigInt(a.id) < BigInt(b.id) ? -1 : 1))
const page = (ch, q) => {
  const id = (k) => (q.get(k) ? BigInt(q.get(k)) : null)
  const [before, after, around, limit] = [id('before'), id('after'), id('around'), Number(q.get('limit') ?? 50)]
  const all = sorted(ch)
  if (around !== null) {
    const at = all.findIndex((m) => BigInt(m.id) >= around), first = Math.max(0, at - Math.floor(limit / 2))
    return (at < 0 ? all.slice(-limit) : all.slice(first, first + Math.max(1, limit))).reverse()
  }
  if (after !== null) return all.filter((m) => BigInt(m.id) > after).slice(0, limit).reverse()
  return all.filter((m) => before === null || BigInt(m.id) < before).slice(-limit).reverse()
}
const HAS = {
  image: (m) => m.attachments.some((a) => a.content_type?.startsWith('image/')), video: (m) => m.attachments.some((a) => a.content_type?.startsWith('video/')),
  file: (m) => m.attachments.length > 0, link: (m) => /https?:\/\//.test(m.content), sound: (m) => m.attachments.some((a) => a.content_type?.startsWith('audio/')),
}
const search = (chs, q) => {
  const has = q.getAll('has'), said = (q.get('content') ?? '').toLowerCase(), limit = Number(q.get('limit') ?? 25)
  const found = chs.flatMap(sorted).filter((m) => (!said || m.content.toLowerCase().includes(said)) && (!has.length || has.some((h) => HAS[h]?.(m)))).sort((a, b) => (BigInt(a.id) < BigInt(b.id) ? 1 : -1))
  const from = q.get('max_id') ? found.filter((m) => BigInt(m.id) < BigInt(q.get('max_id'))) : found
  return { total_results: found.length, messages: from.slice(0, limit).map((m) => [{ ...m, hit: true }]) }
}
let lose = 0
// The Gateway's two sessions, the person's and the bot's: what was said in each, to say again to one that goes on with it.
const session = () => ({ said: [], sockets: new Set() })
const person = session()
const bots = session()
const say = (t, d, to = person) => {
  to.said.push({ op: 0, s: to.said.length + 1, t, d })
  for (const socket of to.sockets) socket.write(frame(JSON.stringify(to.said.at(-1))))
}
const close = (code, of = person) => {
  for (const socket of of.sockets) {
    if (code) socket.write(Buffer.from([0x88, 2, code >> 8, code & 255]))
    socket.end()
  }
  of.sockets.clear()
}
const heron = { id: '9', username: 'heron_bot', bot: true }

const json = (res, body, code = 200) => { res.writeHead(code, { 'content-type': 'application/json' }); res.end(JSON.stringify(body)) }
const picture = (res, body) => { res.writeHead(200, { 'content-type': 'image/png' }); res.end(body) }
const server = createServer((req, res) => {
  const chunks = []
  req.on('data', (c) => chunks.push(c))
  req.on('end', () => {
    const whole = Buffer.concat(chunks), body = whole.toString()
    // What a message is, also where a file comes with it (a form, whose first part says it).
    const asked = () => {
      const form = /name="payload_json"[^]*?\r\n\r\n([^]*?)\r\n--/.exec(body)
      return JSON.parse((form ? form[1] : body) || '{}')
    }
    const url = new URL(req.url, 'http://x')
    const parts = url.pathname.replace(/^\/api(\/v\d+)?/, '').split('/').filter(Boolean).map(decodeURIComponent)
    // Pictures, as Discord's own servers give them to anyone.
    if (parts[0] === 'attachments') { const [, w, h] = /(\d+)x(\d+)/.exec(parts[1]) ?? [0, 400, 300]; return picture(res, paint(parts[1], Number(w), Number(h))) }
    if (['icons', 'avatars', 'emojis', 'channel-icons'].includes(parts[0])) return parts.at(-1).startsWith('404') ? json(res, {}, 404) : picture(res, paint(parts.join('/'), 96, 96))
    if (parts[0] === 'stand-in' && req.method === 'POST') {
      const n = Number(url.searchParams.get('n') ?? 1)
      if (parts[1] === 'drop') close()
      if (parts[1] === 'refuse') close(4004)
      if (parts[1] === 'lose') lose = n
      if (parts[1] === 'say') {
        const where = url.searchParams.get('in') ?? 'dm-1'
        for (let i = 0; i < n; i++) {
          const m = put(msg(where, charles, `${(url.searchParams.get('text') ?? 'Hello').replaceAll('{me}', '<@7>')}${n > 1 ? ` ${i + 1}` : ''}`, 0))
          say('MESSAGE_CREATE', { ...m, guild_id: serverOf(where), member: serverOf(where) ? members[2] : undefined })
        }
      }
      if (parts[1] === 'tell') {
        // Someone writes to the bot: `who` counts the people from 0; the third is the one a trial pairs it with.
        const m = put(msg('dm-bot', members[Number(url.searchParams.get('who') ?? 2)].user, url.searchParams.get('text') ?? 'Hello', 0))
        say('MESSAGE_CREATE', m, bots)
      }
      if (parts[1] === 'heard') return json(res, (history['dm-bot'] ?? []).map((m) => ({ from: m.author.username, text: m.content })))
      if (parts[1] === 'drop-bot') close(undefined, bots)
      if (parts[1] === 'refuse-bot') close(4004, bots)
      return json(res, {})
    }
    const none = () => { res.writeHead(204); res.end() }
    if (req.headers.authorization === 'Bot bot-token') {
      if (parts.join('/') === 'users/@me') return json(res, heron)
      if (parts.join('/') === 'gateway/bot') return json(res, { url: `ws://127.0.0.1:${port}/gateway` })
      if (parts[0] === 'channels' && parts[2] === 'messages' && parts.length === 3) {
        if (req.method === 'GET') return json(res, page(parts[1], url.searchParams))
        const a = asked()
        if ((a.content ?? '').length > 2000) return json(res, { code: 50035, message: 'Invalid Form Body' }, 400)
        let sent = a.nonce && nonces.get(a.nonce)
        if (!sent) {
          sent = put(msg(parts[1], heron, a.content ?? '', 0))
          if (a.nonce) nonces.set(a.nonce, sent)
          say('MESSAGE_CREATE', sent, bots)
        }
        if (lose > 0) { lose--; return json(res, { message: 'Bad Gateway' }, 502) }
        return json(res, sent)
      }
      return none()
    }
    if (req.headers.authorization !== 'person-token' && parts[0] !== 'gateway') return json(res, { message: '401: Unauthorized' }, 401)
    const m = req.method, [kind, ch, what, id, more, last] = parts
    if (m === 'GET' && parts.join('/') === 'users/@me') return json(res, ada)
    if (m === 'POST' && parts.join('/') === 'users/@me/channels') {
      const who = asked().recipients?.[0]
      const u = members.find((x) => x.user.id === who)?.user ?? { id: who, username: who }
      return json(res, chats.find((c) => c.type === 1 && c.recipients[0].id === who) ?? { id: `dm-${who}`, type: 1, recipients: [u] })
    }
    // Somebody who asks to be a friend is answered; a friend is one no more; somebody is blocked, or not any more.
    if (kind === 'users' && what === 'relationships' && id) {
      const at = relationships.findIndex((r) => r.id === id), was = relationships[at]
      if (at >= 0) relationships.splice(at, 1)
      if (m === 'DELETE') { if (was) say('RELATIONSHIP_REMOVE', { id, type: was.type }); return none() }
      const now = { id, type: asked().type ?? 1, nickname: was?.nickname ?? null, user: was?.user ?? members.find((x) => x.user.id === id)?.user ?? { id, username: 'somebody' } }
      relationships.push(now)
      say('RELATIONSHIP_ADD', now)
      return none()
    }
    // Muted, or no longer: a chat, a channel, a whole server.
    if (m === 'PATCH' && kind === 'users' && what === 'guilds') {
      const of = id === '@me' ? null : id
      let s = settings.find((s) => s.guild_id === of)
      if (!s) settings.push((s = { guild_id: of, channel_overrides: [] }))
      const { channel_overrides: over, ...own } = asked()
      Object.assign(s, own)
      for (const [channel_id, o] of Object.entries(over ?? {})) s.channel_overrides = [...s.channel_overrides.filter((x) => x.channel_id !== channel_id), { channel_id, ...o }]
      say('USER_GUILD_SETTINGS_UPDATE', s)
      return json(res, s)
    }
    if (kind === 'guilds' && what === 'messages') {
      const inside = guilds.find((g) => g.id === ch)?.channels.map((c) => c.id) ?? [], only = url.searchParams.getAll('channel_id')
      return json(res, search(only.length ? only : [...inside, ...threads.filter((t) => inside.includes(t.parent_id)).map((t) => t.id)], url.searchParams))
    }
    if (kind === 'channels' && what === 'threads') {
      if (m === 'GET') {
        const q = url.searchParams, name = (q.get('name') ?? '').toLowerCase(), tags = q.getAll('tag'), from = Number(q.get('offset') ?? 0), limit = Number(q.get('limit') ?? 25)
        const all = threads.filter((t) => t.parent_id === ch && t.name.toLowerCase().includes(name) && (!tags.length || tags.some((x) => t.applied_tags.includes(x))))
        all.sort((a, b) => ((b.flags & 2) - (a.flags & 2)) || (BigInt(a.last_message_id ?? a.id) < BigInt(b.last_message_id ?? b.id) ? 1 : -1))
        const some = all.slice(from, from + limit)
        return json(res, { threads: some, total_results: all.length, has_more: all.length > from + limit, first_messages: some.map((t) => history[t.id]?.[0]).filter(Boolean), members: some.filter((t) => joined.has(t.id)).map((t) => ({ id: t.id, user_id: '7' })) })
      }
      // A post of a forum with its first message, or a thread on none.
      const a = asked(), made = idAt(Date.now())
      if (a.message) put({ ...msg(made, ada, a.message.content, 0), id: made })
      const t = thread(made, ch, a.name, ada, 0, { applied_tags: a.applied_tags ?? [] })
      threads.push(t); joined.add(made)
      say('THREAD_CREATE', { ...t, newly_created: true, member: { user_id: '7' } })
      return json(res, t, 201)
    }
    if (kind === 'channels' && what === 'thread-members') {
      if (m === 'PUT') joined.add(ch); else joined.delete(ch)
      say('THREAD_MEMBERS_UPDATE', { id: ch, guild_id: serverOf(ch), ...(m === 'PUT' ? { added_members: [{ user_id: '7' }] } : { removed_member_ids: ['7'] }) })
      return none()
    }
    if (kind === 'channels' && what === 'polls') {
      const poll = history[ch]?.find((x) => x.id === id)
      const picked = (asked().answer_ids ?? []).map(Number)
      const counts = poll.poll.results.answer_counts
      for (const a of poll.poll.answers) {
        let c = counts.find((c) => c.id === a.answer_id)
        if (!c) counts.push((c = { id: a.answer_id, count: 0, me_voted: false }))
        const now = picked.includes(a.answer_id)
        c.count += Number(now) - Number(c.me_voted); c.me_voted = now
      }
      return none()
    }
    if (kind === 'channels' && what === 'pins') {
      const all = (pins[ch] ??= []), at = all.findIndex((x) => x.id === id)
      if (m === 'GET') return json(res, all.map((x) => ({ ...x, pinned: true })))
      if (m === 'PUT' && at < 0) all.unshift(history[ch].find((x) => x.id === id))
      if (m === 'DELETE' && at >= 0) all.splice(at, 1)
      return none()
    }
    // Several channels read at once.
    if (kind === 'read-states' && ch === 'ack-bulk') {
      for (const r of asked().read_states ?? []) { read[r.channel_id] = { last: r.message_id, count: 0 }; say('MESSAGE_ACK', { channel_id: r.channel_id, message_id: r.message_id }) }
      return none()
    }
    if (kind === 'channels' && what === 'messages' && id === 'search') return json(res, search([ch], url.searchParams))
    if (kind === 'channels' && what === 'messages' && parts.length === 3) {
      if (m === 'GET') return json(res, page(ch, url.searchParams))
      if (m === 'POST') {
        const a = asked()
        let sent = a.nonce && nonces.get(a.nonce)
        if (!sent) {
          sent = msg(ch, ada, a.content ?? '', 0)
          // Only those that the person picked are named.
          const may = a.allowed_mentions
          if (may) { sent.mentions = sent.mentions.filter((u) => may.users?.includes(u.id)); sent.mention_everyone &&= Boolean(may.parse?.includes('everyone')) }
          const ref = a.message_reference
          if (ref?.type === 1) {
            const from = history[ref.channel_id]?.find((x) => x.id === ref.message_id)
            Object.assign(sent, { message_reference: ref, message_snapshots: [{ message: from }] })
          } else if (ref) Object.assign(sent, { type: 19, message_reference: { channel_id: ch, message_id: ref.message_id }, referenced_message: history[ch]?.find((x) => x.id === ref.message_id) })
          if (a.poll) sent.poll = { ...a.poll, expiry: new Date(Date.now() + DAY).toISOString(), answers: a.poll.answers.map((x, i) => ({ answer_id: i + 1, ...x })), results: { is_finalized: false, answer_counts: [] } }
          // Up to ten files in one message.
          if (a.attachments?.length) sent.attachments = a.attachments.map((f, n) => (/\.(png|jpe?g|webp)$/i.test(f.filename) ? { ...photo('sent', 800, 600 - n * 60), id: `${sent.id}${n}`, filename: f.filename } : { id: `${sent.id}${n}`, filename: f.filename, size: Math.round(whole.length / a.attachments.length), url: `${here}/attachments/sent-40x40.png`, content_type: 'application/octet-stream' }))
          put(sent)
          if (a.nonce) nonces.set(a.nonce, sent)
          // Its own echo, with the id it was sent with; not for one whose answer is lost, which stays unknown.
          if (lose === 0) say('MESSAGE_CREATE', { ...sent, nonce: a.nonce, guild_id: serverOf(ch) })
        }
        if (lose > 0) { lose--; return json(res, { message: 'Bad Gateway' }, 502) }
        return json(res, sent)
      }
    }
    if (kind === 'channels' && what === 'messages') {
      const it = history[ch]?.find((x) => x.id === id)
      if (more === 'ack') { const manual = asked().manual === true; read[ch] = { last: id, count: 0 }; say('MESSAGE_ACK', { channel_id: ch, message_id: id, ...(manual ? { manual } : {}) }); return json(res, { token: null }) }
      if (more === 'threads') {
        const t = thread(id, ch, asked().name, ada, 0, { message_count: 0 })
        threads.push(t); joined.add(id)
        if (it) it.thread = t
        say('THREAD_CREATE', { ...t, newly_created: true, member: { user_id: '7' } })
        return json(res, t, 201)
      }
      if (!it) return json(res, { code: 10008, message: 'Unknown Message' }, 404)
      if (more === 'reactions') {
        const [name, eid] = last.split(':'), of = (r) => (eid ? r.emoji.id === eid : r.emoji.name === name)
        let r = it.reactions.find(of)
        if (m === 'PUT') { if (!r) it.reactions.push((r = { emoji: { id: eid ?? null, name }, count: 0, me: false })); if (!r.me) { r.me = true; r.count++ } }
        else if (r?.me) { r.me = false; r.count--; it.reactions = it.reactions.filter((x) => x.count > 0) }
        say(m === 'PUT' ? 'MESSAGE_REACTION_ADD' : 'MESSAGE_REACTION_REMOVE', { user_id: '7', channel_id: ch, message_id: id, emoji: { id: eid ?? null, name } })
        return none()
      }
      if (m === 'PATCH') { Object.assign(it, { content: asked().content, edited_timestamp: new Date().toISOString(), mentions: named(asked().content) }); say('MESSAGE_UPDATE', { ...it, guild_id: serverOf(ch) }); return json(res, it) }
      if (m === 'DELETE') { history[ch].splice(history[ch].indexOf(it), 1); say('MESSAGE_DELETE', { id, channel_id: ch }); return none() }
    }
    if (kind === 'users' && m === 'GET') return json(res, members.find((x) => x.user.id === ch)?.user ?? { id: ch, username: ch })
    if (kind === 'channels' && m === 'GET' && parts.length === 2) return json(res, wholeOf(ch) ?? chats.find((c) => c.id === ch) ?? { id: ch, type: ch.startsWith('dm-') ? 1 : 0, recipients: ch.startsWith('dm-') ? [members.find((x) => `dm-${x.user.id}` === ch)?.user ?? charles] : undefined })
    if (kind === 'gifs') return json(res, [])
    none()
  })
})

// A WebSocket server of a few lines: the handshake, and text frames each way (a client's are masked).
function frame(text) {
  const data = Buffer.from(text)
  const head = data.length < 126 ? Buffer.from([0x81, data.length]) : data.length < 65536 ? Buffer.from([0x81, 126, data.length >> 8, data.length & 255]) : Buffer.concat([Buffer.from([0x81, 127]), (() => { const b = Buffer.alloc(8); b.writeBigUInt64BE(BigInt(data.length)); return b })()])
  return Buffer.concat([head, data])
}
server.on('upgrade', (req, socket) => {
  const accept = createHash('sha1').update(req.headers['sec-websocket-key'] + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64')
  socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`)
  socket.write(frame(JSON.stringify({ op: 10, d: { heartbeat_interval: 41250 } })))
  let buf = Buffer.alloc(0)
  socket.on('data', (chunk) => {
    buf = Buffer.concat([buf, chunk])
    while (buf.length >= 2) {
      const opcode = buf[0] & 15
      let len = buf[1] & 127, at = 2
      if (len === 126) { len = buf.readUInt16BE(2); at = 4 } else if (len === 127) { len = Number(buf.readBigUInt64BE(2)); at = 10 }
      const masked = buf[1] & 128
      if (buf.length < at + (masked ? 4 : 0) + len) return
      const mask = masked ? buf.subarray(at, at + 4) : null
      at += masked ? 4 : 0
      const data = Buffer.from(buf.subarray(at, at + len))
      if (mask) for (let i = 0; i < data.length; i++) data[i] ^= mask[i % 4]
      buf = buf.subarray(at + len)
      if (opcode === 8) { socket.end(); return }
      if (opcode !== 1) continue
      const op = JSON.parse(data.toString())
      if (op.op === 1) socket.write(frame(JSON.stringify({ op: 11 })))
      if (op.op === 6) {
        // Gone on with: what was said since, then that it goes on.
        const of = op.d.session_id === 's-bot' ? bots : person
        for (const e of of.said.filter((e) => e.s > op.d.seq)) socket.write(frame(JSON.stringify(e)))
        of.sockets.add(socket)
        say('RESUMED', {}, of)
      }
      if (op.op === 2 && op.d.token === 'bot-token') {
        bots.sockets.add(socket)
        say('READY', { session_id: 's-bot', resume_gateway_url: `ws://127.0.0.1:${port}/gateway`, user: heron, guilds: [] }, bots)
      } else if (op.op === 2) {
        person.sockets.add(socket)
        const newest = (c) => ({ ...c, last_message_id: history[c.id]?.at(-1)?.id ?? c.last_message_id })
        say('READY', {
          session_id: 's-1', resume_gateway_url: `ws://127.0.0.1:${port}/gateway`,
          user: ada, users: [],
          private_channels: chats.map(newest),
          presences, relationships,
          guilds: guilds.map((g) => ({ ...g, channels: g.channels.map(newest), threads: threads.filter((t) => joined.has(t.id) && g.channels.some((c) => c.id === t.parent_id)).map(newest) })),
          read_state: { entries: Object.entries(read).map(([id, r]) => ({ id, last_message_id: r.last, mention_count: r.count })) },
          user_guild_settings: { entries: settings },
          user_settings: { guild_folders: [{ id: null, guild_ids: ['1001'] }, { id: null, guild_ids: ['1002'] }, { id: 77, name: 'Sound', color: 0xe67e22, guild_ids: ['1003', '1004'] }], guild_positions: ['1001', '1002', '1003', '1004'] },
        })
      }
      if (op.op === 35) say('GUILD_MEMBERS_CHUNK', { guild_id: op.d.guild_id ?? '1001', nonce: op.d.nonce, chunk_index: 0, chunk_count: 1, members: [...members].sort((a, b) => b.joined_at.localeCompare(a.joined_at)) })
      if (op.op === 8) {
        const q = (op.d.query ?? '').toLowerCase()
        const found = op.d.user_ids ? members.filter((x) => op.d.user_ids.includes(x.user.id)) : members.filter((x) => [x.nick, x.user.global_name, x.user.username].some((n) => n?.toLowerCase().startsWith(q))).slice(0, op.d.limit || 100)
        say('GUILD_MEMBERS_CHUNK', { guild_id: [op.d.guild_id].flat()[0] ?? '1001', nonce: op.d.nonce, chunk_index: 0, chunk_count: 1, members: found, presences: op.d.presences ? presences.filter((p) => found.some((f) => f.user.id === p.user.id)) : undefined })
      }
    }
  })
  socket.on('close', () => { person.sockets.delete(socket); bots.sockets.delete(socket) })
  socket.on('error', () => {})
})
server.listen(port, '127.0.0.1', () => console.log(`Discord stand-in on http://127.0.0.1:${port} (token: person-token, a bot's: bot-token)`))
