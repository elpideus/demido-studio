# 40. Calls, and Telegram's secret chats

Written 2026-12-05, directly, for wave 3's last item ("calls and Telegram's secret chats, researched first"; the
owner's answers of 2026-12-04). It says what each service's calls need, what the libraries Demido already uses
carry, and what Telegram's secret chats would take; then an order to build in.

How sure each line is: **Read** (the crate's own source in Cargo's cache, `cargo info`, or the page named, on
5 December 2026); **Read (unofficial)** (community documentation); **Not tried** (nothing here was tried against a
real service).

## WhatsApp calls (Read)

`whatsapp-rust` 0.7.0, which the WhatsApp helper already uses, carries calls whole: signalling and the media
plane. Its features:

| Feature | What it brings |
|---|---|
| `voip-runtime` | The relay transport (DTLS and SCTP over WhatsApp's relay, through `webrtc-dtls` 0.12, `webrtc-sctp` 0.17, `webrtc-data` 0.17, all MIT/Apache-2.0), SRTP, the call state machine |
| `voip-mlow` | The above, and a pure-Rust adapter for MLOW, WhatsApp's own codec: the call takes and gives 16 kHz mono 16-bit PCM in 60 ms frames |
| `voip-libopus` | Native Opus through the `opus` crate (0.3, MIT/Apache-2.0, which builds libopus, BSD) |
| `voip` | Both |

The API (`client.voip()`): `call(&peer).audio(source, sink).start()` for an outgoing call; `Event::IncomingCall`,
then `accept(&incoming).audio(…).start()` or `reject(&incoming)`; `Event::MissedCall` and
`Event::CallEndedElsewhere` (answered on another device). A `CallHandle` gives `events()` (relay up, video state,
the call ended), `set_muted`, `hangup`, `start_video` with an H.264 source and sink, screen sharing. Group calls
and call links are there too. Its own notes (`agent_docs/voip_audio_codecs.md`) say the native Opus path "was
verified against Android/Web implementations and with a live full-duplex Android call", and that MLOW "remains
the compatibility default".

So a WhatsApp voice call needs, in Demido: the helper built with `voip-mlow` (no C library); the person's
microphone carried from the window to the helper as 16 kHz PCM, and the other side's voice back, through the core
(the window already sends 16 kHz PCM for dictation and plays 24 kHz PCM read aloud, DECISIONS V2 and V11); and
a call's own place in the window: ringing with Answer and Decline, the call with Mute and Hang up, and a Call
button in a direct chat. Video is a second step: the helper takes and gives H.264, which a browser encodes and
decodes with WebCodecs.

What it risks: the same as linking WhatsApp at all (G2): an unofficial client, which WhatsApp may notice and
ban. A call is louder than a message: it reaches WhatsApp's relays as a device that is not WhatsApp's own app.

## Discord calls and voice channels (Read)

Discord documents its voice connections for bots (docs.discord.com, Voice, read 2026-12-05): a voice gateway
(version 8), a UDP connection, Opus, transport encryption, and, from 1 March 2026, **only end-to-end encrypted
calls** for direct messages, group messages, voice channels and Go Live ("we will only support E2EE calls
starting on March 1st, 2026"): the DAVE protocol. A person's account speaks the same protocol; a direct
message's call is started through the Gateway's voice state with the direct message's channel, and its ringing
is described by discord-userdoccers (Read (unofficial)).

`songbird` 0.6.1 (ISC) is a Rust voice driver that does all of it, DAVE included (through `davey` 0.2, MIT), and
can be driven without a bot framework: it is given the endpoint, session and token the Gateway hands out. It is
built for servers' voice channels; whether its driver joins a direct message's call (which has no server) is
not known until tried.

So joining a server's voice channel (G37 lists who is in each) and a direct message's call are reachable, with
the same audio path in the window as WhatsApp's, at 48 kHz.

## Telegram calls (Read)

Telegram documents how a call is set up and its key agreed (`phone.requestCall`, `acceptCall`, `confirmCall`,
`discardCall`, `sendSignalingData`, and the Diffie-Hellman exchange, core.telegram.org/api/end-to-end/voice-calls),
but not the media: "Other negotiations will be eventually documented elsewhere." Since app version 7.0 (August
2020) the media is `tgcalls`, Telegram's C++ library on Google's WebRTC, whose signalling format is defined only by
its source. No Rust library does it. Building it would mean either linking Google's WebRTC and `tgcalls` (a large
C++ build in every installer), or writing it again from their source, against a format Telegram may change at
any app release. **Not to build now.**

## Telegram's secret chats (Read)

Documented in full by Telegram (core.telegram.org/api/end-to-end and its pages on perfect forward secrecy,
sequence numbers and files): a Diffie-Hellman exchange (`messages.requestEncryption`, `acceptEncryption`), each
message encrypted on the device with MTProto 2.0's scheme, the secret layer's own TL objects (`decryptedMessage`,
`decryptedMessageMediaDocument`…), keys renewed every hundred messages or a week, files encrypted on their own.
`grammers` 0.12 carries the API's calls and updates (`updateEncryption`, `updateNewEncryptedMessage`,
`messages.sendEncrypted`) but not the secret layer's objects nor the encryption: Demido would write them, from the
documentation, in the core.

What it means for the person: a secret chat lives on one device. One started or accepted in Demido is read only
in Demido, never on the phone (Telegram's desktop apps have none). A request someone sends reaches every device;
the first to accept it keeps it. So Demido must not accept requests by itself, and must say, when the person
starts one, that it will be in Demido only.

## The order

1. **WhatsApp voice calls**, one to one: incoming and outgoing, from the window, with the helper's `voip-mlow`.
   Everything needed is in a library already used, verified by its authors against real calls.
2. **Discord**: a server's voice channel, then a direct message's call, through `songbird` with DAVE.
3. **Telegram's secret chats**, written from Telegram's documentation, started only by the person, never
   accepted by Demido on its own.
4. **WhatsApp video calls** (WebCodecs' H.264 in the window).
5. **Telegram calls**: not until a documented, or a Rust, way exists.

None of it can be tried without a real account and a second phone; each step is built against a stand-in and
tried with the owner.
