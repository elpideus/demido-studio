#!/usr/bin/env node
// A stand-in for Discord as a person's account sees it, for trying the window with no real account (DECISIONS G36,
// G37, G48): `GET /api/users/@me`, a channel's messages, sending, opening a direct message, and a Gateway (`/gateway`)
// whose READY gives a direct message and a server with roles, text and voice channels, and which answers the member
// list's ops (35: the recent members, 8: by name, with presences). Its token is "person-token".
//
// It keeps one message for a nonce, gives its messages by pages, goes on with a session (Resume, with what was said
// meanwhile), and breaks when asked to: `POST /stand-in/drop` (every connection to the Gateway ends), `/stand-in/refuse`
// (they are closed as for a token that is no longer valid), `/stand-in/lose?n=3` (the next 3 messages sent arrive, and
// their answers do not), `/stand-in/say?text=…&n=1` (Charles writes, n times).
//
// It has a bot too, `heron_bot` (its token is "bot-token"), with a Gateway session of its own: `POST /stand-in/tell?text=…
// &who=2` (someone writes to it), `/stand-in/heard` (what it answered), `/stand-in/drop-bot`, `/stand-in/refuse-bot`.
//
//   node core/dev/discord-stand-in.mjs 8462
//   DEMIDO_DEV_DISCORD=http://127.0.0.1:8462 core/target/debug/demido serve …   (development builds only)
import { createServer } from 'node:http'
import { createHash } from 'node:crypto'

const port = Number(process.argv[2] ?? 8462)
const NAMES = ['Mary', 'Percy', 'Charles', 'Grace', 'Alan', 'Edsger', 'Barbara', 'Ken', 'Dennis', 'Frances', 'Margaret', 'Linus', 'Radia', 'Hedy', 'Annie', 'Katherine', 'Dorothy', 'Mae', 'Ida', 'Sophie', 'Emmy', 'Rosalind', 'Lise', 'Vera', 'Chien', 'Tim', 'Vint', 'Bob', 'Joan', 'Evelyn']
const members = NAMES.map((n, i) => ({
  user: { id: `u${i + 10}`, username: n.toLowerCase(), global_name: n, ...(i === 29 ? { bot: true, username: 'heronbot', global_name: 'Heron Bot' } : {}) },
  nick: i === 0 ? 'Warden Mary' : null,
  roles: i < 3 ? ['r-wardens'] : i < 8 ? ['r-fans'] : [],
  joined_at: new Date(Date.UTC(2026, 0, 1 + i)).toISOString(),
}))
const status = (i) => (i % 4 === 0 ? 'online' : i % 4 === 1 ? 'idle' : i % 7 === 2 ? 'dnd' : 'offline')
const presences = members.map((m, i) => ({ user: { id: m.user.id }, status: status(i) })).filter((p) => p.status !== 'offline')
const ada = { id: '7', username: 'ada', global_name: 'Ada' }
let count = 0
// An id as Discord makes them: its time, counted from the first second of 2015, then a number.
const idAt = (ms) => String((BigInt(ms - 1420070400000) << 22n) + BigInt(count++ % 4096))
const msg = (channel, author, content, minutes) => {
  const at = Date.now() - minutes * 60_000
  return { id: idAt(at), channel_id: channel, author, content, timestamp: new Date(at).toISOString() }
}
const history = {
  'dm-1': [msg('dm-1', members[2].user, 'Tea at four?', 30), msg('dm-1', ada, 'Yes, at four.', 25)],
  'c-gen': [msg('c-gen', members[0].user, 'Welcome to Heron Watch. Sightings go in this channel.', 120), msg('c-gen', members[4].user, 'A grey heron by the north pond this morning.', 60), msg('c-gen', members[1].user, 'Photos, please!', 55)],
}
const nonces = new Map()
const page = (ch, q) => {
  const id = (k) => (q.get(k) ? BigInt(q.get(k)) : null)
  const [before, after, around, limit] = [id('before'), id('after'), id('around'), Number(q.get('limit') ?? 50)]
  const all = [...(history[ch] ?? [])].sort((a, b) => (BigInt(a.id) < BigInt(b.id) ? -1 : 1))
  if (around !== null) return all.filter((m) => BigInt(m.id) === around)
  if (after !== null) return all.filter((m) => BigInt(m.id) > after).slice(0, limit).reverse()
  return all.filter((m) => before === null || BigInt(m.id) < before).slice(-limit).reverse()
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
const server = createServer((req, res) => {
  let body = ''
  req.on('data', (c) => (body += c))
  req.on('end', () => {
    const url = new URL(req.url, 'http://x')
    const parts = url.pathname.replace(/^\/api/, '').split('/').filter(Boolean)
    if (parts[0] === 'stand-in' && req.method === 'POST') {
      const n = Number(url.searchParams.get('n') ?? 1)
      if (parts[1] === 'drop') close()
      if (parts[1] === 'refuse') close(4004)
      if (parts[1] === 'lose') lose = n
      if (parts[1] === 'say') {
        for (let i = 0; i < n; i++) {
          const m = msg('dm-1', members[2].user, `${url.searchParams.get('text') ?? 'Hello'}${n > 1 ? ` ${i + 1}` : ''}`, 0)
          history['dm-1'].push(m)
          say('MESSAGE_CREATE', m)
        }
      }
      if (parts[1] === 'tell') {
        // Someone writes to the bot: `who` counts the people from 0; the third is the one a trial pairs it with.
        const m = msg('dm-bot', members[Number(url.searchParams.get('who') ?? 2)].user, url.searchParams.get('text') ?? 'Hello', 0)
        ;(history['dm-bot'] ??= []).push(m)
        say('MESSAGE_CREATE', m, bots)
      }
      if (parts[1] === 'heard') return json(res, (history['dm-bot'] ?? []).map((m) => ({ from: m.author.username, text: m.content })))
      if (parts[1] === 'drop-bot') close(undefined, bots)
      if (parts[1] === 'refuse-bot') close(4004, bots)
      return json(res, {})
    }
    if (req.headers.authorization === 'Bot bot-token') {
      if (parts.join('/') === 'users/@me') return json(res, heron)
      if (parts.join('/') === 'gateway/bot') return json(res, { url: `ws://127.0.0.1:${port}/gateway` })
      if (parts[0] === 'channels' && parts[2] === 'messages' && parts.length === 3) {
        if (req.method === 'GET') return json(res, page(parts[1], url.searchParams))
        const asked = JSON.parse(body || '{}')
        if ((asked.content ?? '').length > 2000) return json(res, { code: 50035, message: 'Invalid Form Body' }, 400)
        let sent = asked.nonce && nonces.get(asked.nonce)
        if (!sent) {
          sent = msg(parts[1], heron, asked.content ?? '', 0)
          ;(history[parts[1]] ??= []).push(sent)
          if (asked.nonce) nonces.set(asked.nonce, sent)
          say('MESSAGE_CREATE', sent, bots)
        }
        if (lose > 0) { lose--; return json(res, { message: 'Bad Gateway' }, 502) }
        return json(res, sent)
      }
      res.writeHead(204)
      return res.end()
    }
    if (req.headers.authorization !== 'person-token' && parts[0] !== 'gateway') return json(res, { message: '401: Unauthorized' }, 401)
    const m = req.method
    if (m === 'GET' && parts.join('/') === 'users/@me') return json(res, ada)
    if (m === 'POST' && parts.join('/') === 'users/@me/channels') {
      const who = JSON.parse(body || '{}').recipients?.[0]
      const u = members.find((x) => x.user.id === who)?.user ?? { id: who, username: who }
      return json(res, { id: `dm-${who}`, type: 1, recipients: [u] })
    }
    if (parts[0] === 'channels' && parts[2] === 'messages' && parts.length === 3) {
      const ch = parts[1]
      if (m === 'GET') return json(res, page(ch, url.searchParams))
      if (m === 'POST') {
        const asked = JSON.parse(body || '{}')
        let sent = asked.nonce && nonces.get(asked.nonce)
        if (!sent) {
          sent = msg(ch, ada, asked.content ?? '', 0)
          ;(history[ch] ??= []).push(sent)
          if (asked.nonce) nonces.set(asked.nonce, sent)
          // Its own echo, with the id it was sent with; not for one whose answer is lost, which stays unknown.
          if (lose === 0) say('MESSAGE_CREATE', { ...sent, nonce: asked.nonce })
        }
        if (lose > 0) { lose--; return json(res, { message: 'Bad Gateway' }, 502) }
        return json(res, sent)
      }
    }
    if (parts[0] === 'users' && m === 'GET') return json(res, members.find((x) => x.user.id === parts[1])?.user ?? { id: parts[1], username: parts[1] })
    if (parts[0] === 'channels' && m === 'GET' && parts.length === 2) return json(res, { id: parts[1], type: parts[1].startsWith('dm-') ? 1 : 0, recipients: parts[1].startsWith('dm-') ? [members[2].user] : undefined })
    if (parts[0] === 'gifs') return json(res, [])
    res.writeHead(204); res.end()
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
        const last = (ch) => history[ch]?.at(-1)?.id
        say('READY', {
          session_id: 's-1', resume_gateway_url: `ws://127.0.0.1:${port}/gateway`,
          user: ada, users: [],
          private_channels: [{ id: 'dm-1', type: 1, recipients: [members[2].user], last_message_id: last('dm-1') }],
          presences: [],
          guilds: [{
            id: 'g1', name: 'Heron Watch', owner_id: 'u10', member_count: members.length,
            roles: [
              { id: 'g1', name: '@everyone', position: 0, permissions: '1024' },
              { id: 'r-wardens', name: 'Wardens', position: 2, hoist: true, color: 0x3498db, permissions: '268435456' },
              { id: 'r-fans', name: 'Fans', position: 1, hoist: false, color: 0xf1c40f, permissions: '0' },
            ],
            members: [{ user: ada, roles: [] }],
            presences,
            channels: [{ id: 'c-gen', type: 0, name: 'general', position: 0, last_message_id: last('c-gen') }, { id: 'c-photos', type: 0, name: 'photos', position: 1 }, { id: 'c-voice', type: 2, name: 'Talk', position: 2 }],
            voice_states: [{ user_id: 'u11', channel_id: 'c-voice', member: members[1] }],
          }],
        })
      }
      if (op.op === 35) say('GUILD_MEMBERS_CHUNK', { guild_id: 'g1', nonce: op.d.nonce, chunk_index: 0, chunk_count: 1, members: [...members].sort((a, b) => b.joined_at.localeCompare(a.joined_at)) })
      if (op.op === 8) {
        const q = (op.d.query ?? '').toLowerCase()
        const found = op.d.user_ids ? members.filter((x) => op.d.user_ids.includes(x.user.id)) : members.filter((x) => [x.nick, x.user.global_name, x.user.username].some((n) => n?.toLowerCase().startsWith(q))).slice(0, op.d.limit || 100)
        say('GUILD_MEMBERS_CHUNK', { guild_id: 'g1', nonce: op.d.nonce, chunk_index: 0, chunk_count: 1, members: found, presences: op.d.presences ? presences.filter((p) => found.some((f) => f.user.id === p.user.id)) : undefined })
      }
    }
  })
  socket.on('close', () => { person.sockets.delete(socket); bots.sockets.delete(socket) })
  socket.on('error', () => {})
})
server.listen(port, '127.0.0.1', () => console.log(`Discord stand-in on http://127.0.0.1:${port} (token: person-token, a bot's: bot-token)`))
