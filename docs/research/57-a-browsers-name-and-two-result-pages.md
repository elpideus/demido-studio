# 57. A browser's name, and Brave's and Bing's result pages

Written 2026-12-11, for wave 4's "Search: a browser's name, and Brave's and Bing's pages (DECISIONS N21)". The owner
asked for both of N7's left-out things on 2026-12-04 and confirmed after being told what they change ("Build it
anyway"). How sure each line is: **Tried** (this computer, 11 December 2026, a handful of requests, each page asked
once with what Chrome 158 sends for a typed address) or **Read** (the pages' own markup and scripts).

## A browser's name (DECISIONS N22)

Demido's browser already says and sends what an ordinary Chrome does (Z18). The reader now does the same for the pages
a model reads and for DuckDuckGo's search page and form, by default, with a setting to go back to Demido's own name:
the reduced name (`Mozilla/5.0 (X11; Linux x86_64) … Chrome/158.0.0.0 Safari/537.36`), the client hints Chrome sends
on every request (`Sec-CH-UA` with its brands in its order, `-Mobile`, `-Platform`), the person's languages weighed
as Chrome weighs them (`it-IT,it;q=0.9`), and the `Sec-Fetch-*` set of a typed address (a form sent from its page:
same origin, with an `Origin`). The version is Demido's browser's when it is downloaded, so that the reader and the
browser say the same; otherwise the stable one Chrome for Testing lists.

What stays Demido's, and why: every `robots.txt` (followed still, and a browser never asks for one); the interfaces
made for programs, which ask a program to say who it is (Wikimedia's rules for its interface ask exactly that);
anything Demido fetches for itself. What a browser's name does not change: how the connection looks. A site that
checks the TLS and HTTP/2 particulars still sees a program. Making those look like Chrome's is what the projects N7
named do, and it is getting round a site's checks.

Tried with Qwen3 4B on a scratch Demido: asked how long grey herons live, it searched; DuckDuckGo answered under a
browser's name, the first result's page was read the same way, and the model answered from it.

## Brave's result page

`https://search.brave.com/search?q=grey+heron+lifespan&source=web` answered 200 with 20 web results. None has an
address. Each result's link is `/go/v1/<token>`, and the page's own data (what its scripts start from) holds the same
token as the result's `url`. Brave's head script calls this the "URL cloak": when the page is shown, each such link
is turned into `/go/v1#<token>`, and pressing it opens a page that works the address out in WebAssembly and goes there
(or asks to confirm). Asked for, that page is the script, not a redirect. Under each title the page shows a site and a
path, but the path is a breadcrumb (`› home › birds › grey heron`, `› species › entry.php` with its question dropped),
not the address.

So the addresses are kept from anything that is not a person pressing a link, on purpose. Taking them out means
undoing the cloak. Demido does not.

## Bing's result page

`https://www.bing.com/search?q=grey+heron+lifespan` answered 200, its search box holding the whole search, and ten
results for "grey" alone: two dictionaries, Merriam-Webster on gray and grey, Wikipedia's Grey, a bank called Grey,
Grey's Anatomy. The same after loading Bing's home page first and sending back its own cookies (`MUID` and eleven
more), the same with the spaces written as `%20`, and the same in its RSS (`&format=rss`). Bing's links are readable
(each carries its address in base64, as DuckDuckGo's carry theirs), but the results are not for what was asked. The
same address opened in a browser (the desktop app's own browser pane) gets herons: Wikipedia's Grey heron and an
answer of about five years. So this is what Bing gives a caller it does not take for a person. Getting
Bing to answer properly would mean making the connection itself pass for Chrome's.

## What it suggests

Neither page is held by `robots.txt` alone, which the owner chose to set aside: each is held by a protection, and
Demido does not get round protections (it solves no puzzle for a person, N21). So neither is a search rung (DECISIONS
N23), and the choice is the owner's:

1. Brave's results are already Demido's, with the owner's own Brave key (N17): Brave gives $5 of searches a month.
2. Brave's page could give each result's title, site and lines without an address: no page to open, and the first
   page could not be read for the model (N8).
3. Demido's browser (Z18) could open Brave's page and press each result as a person does: a page load for each, with
   the browser downloaded, and still Brave deciding whether it answers.
