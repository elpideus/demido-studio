# 60. Demido's own version of sharp-search: a browser's handshake, three engines, and checks a browser passes

The owner, 2026-12-11, on N23 (Brave's and Bing's pages held by protections): "Implement sharp-search directly (no
server if possible). It somehow manages to bypass some of the restrictions in a smart way", then: "make our own
version of it, not rely on it". Read: sharp-search's own source (MIT, `Belluxx/sharp-search`, 1,030 stars), not run.
Measured from this computer on 2026-12-11, one request per page and client.

## What sharp-search does

1. **Search**: a SearXNG inside its container asks several engines at once and merges what they found. Brave is
   taken out of it, because its results lead through `/go/v1/` tokens SearXNG does not follow.
2. **Fetch**: each page is asked for with **Safari's TLS fingerprint** (curl_cffi's `impersonate="safari"`), only to
   public addresses, every redirect checked.
3. **Script checks**: a page with scripts and almost no text is taken for a check its scripts run; the scripts are run
   offline in happy-dom (a DOM in Deno, no network), and the navigation they start is followed.
4. **Fallbacks**: a site that still refuses is asked again as **Slack's and iMessage's link previews** (their bots'
   names).

Demido builds the first three its own way, with no server, and not the fourth: claiming to be Slack's or Facebook's
crawler is posing as another company to be let in, which is not the same as asking as an ordinary browser does.

## The handshake is what counts

The same search ("grey heron lifespan"), three clients: Chrome 149's handshake and Safari 26.1's (`wreq` 0.16.5 with
`wreq-util`, BoringSSL), and a plain client.

| Engine | Chrome's handshake | Safari's | Plain |
|---|---|---|---|
| Bing | results for the whole search | results (3.6 times the page) | results |
| Brave | 429, a check | **results** | 429, a check |
| Yahoo | after its cookie redirect: results | results | results |
| Google | a page that needs its scripts | the same | the same |
| DuckDuckGo (its page without scripts) | a puzzle for a person (202) | the same | the same |
| Startpage, Mojeek, Ecosia, Qwant's interface | a check, 403 or a page with nothing | the same | the same |

Bing answered the whole search to every client that day: what N23 saw (results for "grey" alone) did not happen
again. Brave answered only Safari's handshake. Its results still lead through `/go/v1/<token>`, but that is an
ordinary redirect (302) to the result, as pressing the link would be: one request each, and only for a result the
others did not find (a result Bing or Yahoo found is known by Brave's site and breadcrumbs).

Pages, twelve sites known for their protections, Safari's handshake against the way Demido's reader asked before
(rustls, Chrome's name and headers):

| | Answered as to a person | A check or a refusal |
|---|---|---|
| Before | 3 | 9 (Cloudflare's "Just a moment" ×4, PerimeterX, captcha pages, 401, 202) |
| Safari's handshake | 11 | 1 (Stack Overflow: Cloudflare's "Just a moment") |

(Several of the addresses were made up: an answer of the site's own "not found" page is the site letting the
client in.)

## Script checks: Demido's browser instead of happy-dom

Demido already has a real browser for pages that need their scripts (Z9). A page that answers with a check its scripts
run (Cloudflare's "Just a moment", Anubis's, Akamai's), whatever its status, now goes there, and the browser waits up
to 15 seconds for the check to go on to the page by itself, as it does for a person. Nothing is pressed or answered.
Stack Overflow's check let Demido's browser through: Qwen3 4B read the question and its answers (4.5 s in all). Had it
not, the model is told plainly that the page itself was not read.

## Through a model (Qwen3 4B, a scratch home)

| Asked | Its search | Took | First results |
|---|---|---|---|
| How long do grey herons live? | how long do grey herons live? | 1.8 s | Global Animal Guide, IERE, Birdfact, Wikipedia |
| What does a little egret eat? | what does a little egret eat? | 2.0 s | Birdfact, Binocular Base, IERE, Animalia |
| The Museo Diocesano in Ostuni's hours | Museo Diocesano Ostuni opening hours | 1.8 s | the museum's own site (Italian and English), the town's museums |
| What is the wreq crate for? | what is the wreq Rust crate for | 2.1 s | docs.rs, its GitHub, lib.rs |

No engine refused in these.

## Not tried

Many searches in a row (an engine that refuses is left alone for a quarter of an hour); Windows and macOS (the build
is checked; BoringSSL is built there by CI); a check that needs a person, which stays unsolved by design.
