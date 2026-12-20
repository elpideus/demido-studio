# 68. Messaging's last pieces: Discord's member list, stickers, calls

Written 2026-12-20, for the open messaging line of `docs/TODO.md` (the owner's answers of 2026-12-04). Most of that line
was built in December (DECISIONS G35 to G47); this note is about what was left, read again because the services and
the libraries move. How sure each line is: **Read** (the documents or the source, that day), **Tried** (here).

## Discord's member list

G37 left it out because Discord's own app fills its list through a Gateway subscription whose payload is not
documented. Read again in discord-userdoccers (`pages/gateway/*.mdx`, last changed 2026-08-27; **Read**):

- Op 14 (Guild Subscriptions) is still marked deprecated, op 37 (Guild Subscriptions Bulk) still has no payload, and
  `GUILD_MEMBER_LIST_UPDATE` is still not described. Building on them would still be building on captured traffic.
- **Op 8, Request Guild Members**, is documented for a person's account: an empty query with no limit asks for every
  member, which Discord allows a person who has Manage Roles, Kick Members or Ban Members there; a query asks for up
  to 100 whose username or nickname starts with it; `user_ids` asks for up to 100 by id; `presences: true` brings who
  is online. The answer is Guild Members Chunks of up to 1,000, each with `chunk_index`, `chunk_count` and the nonce
  sent.
- **Op 35, Search Recent Members**, is documented for any member: the 10,000 who joined most recently, 1,000 at a time,
  paged by the earliest-joined member's id (`continuation_token`). No presences.
- The REST ways are not for Demido: `GET /guilds/{id}/members/search` is not usable by user accounts, and `POST
  /guilds/{id}/members-search` needs Manage Server.
- READY (no capabilities asked, as Demido asks none) gives each server's `roles` (with `hoist`, `position`, `color`,
  `permissions`), `owner_id`, `member_count`, the person's own member, and presences of friends and those the
  account shares a server with.

So a real member list can be built from what is documented: everything for those who may see everything, the most
recent 10,000 for everyone else, and a search by name for anyone. Laid out as Discord lays its list out: hoisted
roles by position, then Online, then Offline. Who is online is only known for some (presences come for friends, in
op 8's answers, and as they change), so a person Discord said nothing of is shown as offline. Discord's own list is
per channel (who can see it); this one is per server. **Built: G48.**

## WhatsApp's sticker store

whatsapp-rust 0.9.0 came out on 2026-12-18 (**Read**, its source from crates.io). Its stickers: `fetch_sticker_pack(id,
locale)` (one pack from `static.whatsapp.net`, by its id, as 0.7 had), favourite stickers kept in step with the phone
through app state (`favoriteSticker`, `removeRecentSticker`, as WhatsApp Web's own sync actions), and sticker pack
messages (`create_sticker_pack_zip`, `build_sticker_pack_message`: a pack sent in a chat as one message). The list of
packs WhatsApp's store shows is still not in it, nor documented anywhere found. So G40 stands: no store.

## Telegram's calls

G42 put Telegram's calls off "until there is a documented or Rust way to carry their media": Telegram documents how a
call is set up (`phone.requestCall` and the rest, and the key exchange), not its media, which in Telegram's own apps is
`tgcalls` on Google's WebRTC, speaking its own protocol to Telegram's UDP reflectors. Read again on 2026-12-20:

- **Telegram Web A now makes 1-on-1 calls in the browser** (Ajaxy/telegram-tt, GPL-3.0-or-later; "Calls: Rewrite
  1-on-1 calls", #7763, 2026-12-19; **Read**, its source at commit ebbfd41). It speaks tgcalls 13.0.0's protocol over
  the browser's own WebRTC: `phone.requestCall` with `library_versions: ["13.0.0"]` and layers 65 to 92, ICE through
  the `phoneConnectionWebrtc` TURN and STUN servers Telegram gives (STUN only when `p2p_allowed`, else relay only),
  and the signaling tgcalls 13 expects: JSON messages (`InitialSetup`, `NegotiateChannels`, `Candidates`,
  `MediaState`), gzip'd, encrypted with the call's key (AES-256-CTR, a message key from SHA-256 over part of the key,
  sequence numbers and a replay window of 64), carried over a small SCTP association of its own inside
  `phone.sendSignalingData` / `updatePhoneCallSignalingData`. Telegram's settings for calls (`phone.getCallConfig`
  and the call's own `custom_parameters`) say whether SCTP is used and its timers. Native apps answer it; that is the
  point of the rewrite. The code is in `src/lib/calls/{p2p,sdp,signaling}` (about 107 KB of TypeScript) with the steps
  in `src/global/actions/apiUpdaters/calls.async.ts`, `src/api/gramjs/methods/phoneCallState.ts` and
  `src/util/phoneCallEngine.ts`.
- The key exchange is Telegram's documented one: the caller sends `sha256(g_a)`, the callee its `g_b`, the caller then
  `g_a` and the key's fingerprint (the last 8 bytes of SHA-1 of the key); both check the prime is Telegram's own
  2048-bit one, the public values are in the safe range, and `g_a` matches the hash promised. The key is shown as four
  emojis from SHA-256 of the key and `g_a`, from Telegram's table.
- grammers 0.12 (Demido's Telegram library) has every `phone.*` function and both updates in its schema.

So Telegram's calls can be built as Vesktop-style clients build such things: with the service's own client code
(research note 41). Telegram Web A's call code is GPL-3.0-or-later, as Demido is, so it is ported, not rewritten: copied
unchanged into the window (`apps/web/src/features/messages/tgcalls/lib/calls`), with small stand-ins for the parts of
Telegram Web A it took from elsewhere (its buffer helpers, its gramjs hashes and AES-CTR, now the browser's WebCrypto,
which answers later, so two calls are awaited). The core relays; it never holds the key. **Built: G49.**

Measured, in Node, with the ported code itself (`apps/web/scripts/check-tgcalls.mjs`): two phones' key exchange
agree on one key and the same four emojis; a prime not Telegram's, a `g_a` that is not the one promised, a wrong
fingerprint and a second key in one call are refused; two signaling channels carry 20 and 10 messages both ways in
order and a 34 KB one in pieces, with one packet in five lost and sent again by the SCTP; a packet under another key is
dropped. In the window, between two development servers with stand-in accounts and a stand-in of Telegram's side of
calls (`core/dev/telegram-calls-stand-in.mjs`): both directions rang, were answered, connected over WebRTC and
showed the same four emojis on both sides; hung up, declined and stopped before an answer left "Voice call · 22 s",
"Voice call declined" / "Voice call, not answered" and "Voice call, not answered" / "Missed voice call" in the chats.
The browser pane blocks the microphone and the camera, so no voice or picture went through, and no real Telegram
call was made.
