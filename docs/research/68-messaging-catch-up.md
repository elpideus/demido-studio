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
