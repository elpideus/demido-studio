# 55. Stocks in Markets, and characters as files

Written 2026-12-10, for wave 4's "Small: a picture and a voice for characters (E5); stocks in Markets" (the owner's
order of 2026-12-04). How sure each line is: **Read** (the maker's own page, 10 December 2026) or **Tried**.

## Stocks: which feed (DECISIONS M21 to M23)

Note 33 (24 November) found no stock feed without a key that does not hide behind a check meant for people (Stooq),
and left stocks waiting for a key of the person's, as search had (N17). The feeds with a free key, read again:

| Feed | Free plan | May the person see the prices? | Read |
|---|---|---|---|
| **Tiingo** | End-of-day prices (30+ years), the 24x5 consolidated intraday feed and IEX, search; 50 requests an hour, 1,000 a day, 500 symbols a month | **Yes**: "Internal use means you may only use the data for your own personal use and you may not display or share the data with another person or organization" (its pricing page) | Its pricing and documentation pages |
| Twelve Data | 8 requests a minute, 800 a day | **No**: Basic is "Internal non-display usage … only. The data cannot be displayed to users … or used in production systems"; display starts with Grow, $79 a month | Its pricing page |
| Alpha Vantage | 25 requests a day | Not the question: 25 a day is not a chart that is looked at | Comparison pages only |
| Finnhub | Quotes; candles are on its paid plans, by its own pricing page as others report it | – | Comparison pages only |

**Taken: Tiingo, with the person's own token.** Its free plan is for the person's own use, which a person's own
Demido showing them prices is; a Demido shown to others would not be, as with Coinbase (note 33).

What Tiingo answers (Read, its documentation):

- `GET /tiingo/daily/<ticker>/prices?startDate=…&resampleFreq=daily|weekly`: `date`, `open` … `volume`, and the same
  adjusted for splits and dividends (`adjOpen` … `adjVolume`, CRSP's method); US prices by 5:30 PM Eastern, corrected
  until 8 PM.
- `GET /tiingo/equity/intraday/<ticker>/prices?startDate=…&resampleFreq=5min|1hour&columns=open,high,low,close,volume`:
  the 24x5 consolidated feed (many venues, Sunday 8 PM to Friday 8 PM Eastern), which Tiingo now recommends over IEX
  for new integrations and includes on every plan; volume only when the columns are asked for.
- `GET /tiingo/utilities/search?query=…`: ticker, name, asset type (Stock, ETF, Mutual Fund), whether still quoted.
  Marked beta by Tiingo: its answer may change.
- The token goes in a header, `Authorization: Token <token>`, never in the address.

So a stock's daily and weekly candles are the adjusted ones (a split does not cut the chart in two); its intraday
ones are the consolidated feed's in regular hours. With 50 requests an hour, a stock's candles are kept 5 to 30
minutes, a search a day, "Ask again" within a minute is answered from what was kept, and Demido stops asking at 46 in
the hour, showing the kept candles with their age. Not tried against Tiingo itself: it needs a token of the owner's.
Tried against a stand-in answering in the shapes above.

## Characters as files (E9)

People share characters between chat apps as **character cards** (Read, the specifications):

- **Version 2** (`chara_card_v2`, malfoyslastname/character-card-spec-v2): `name`, `description`, `personality`,
  `scenario`, `first_mes`, `mes_example`, and `creator_notes` (never in a prompt), `system_prompt`,
  `post_history_instructions`, `alternate_greetings`, `character_book` (a lore book), `tags`, `creator`,
  `character_version`, and `extensions`, where an app keeps its own fields under a name of its own and must not lose
  others'.
- **Version 3** (`chara_card_v3`, kwaroran/character-card-spec-v3): the same and more (`nickname`, which stands for
  `{{char}}`, assets, dates). In a PNG it is a `tEXt` chunk named `ccv3`, read before a version 2 `chara`.
- In a PNG, the card is a `tEXt` chunk named `chara`, its JSON in base64; the PNG is the character's picture.

Demido writes version 2 (what every app reads), its own fields under `extensions.demido`, into the picture when it is
a PNG, or as JSON with the picture inside as a `data:` address. It reads versions 1 to 3, as JSON or as a PNG. A card
from another app is made into a Demido character, not kept as a card: its instructions are made from its system
prompt, description, personality, scenario, examples and first message, and its lore book and other greetings are left
out, and said so. **Tried**: a character written out as a PNG card and read back by the command line and the API; a
version 2 card as JSON, and as a PNG with a version 3 card beside it.

## A character's voice (E7)

Voice mode speaks only in Kyutai's donated voices (V7, the owner's decision of 2026-11-22), so a character's voice is
one of those, chosen for it; not a recording of someone. Its sessions are read aloud and spoken in it, whatever voice
the person chose for voice mode.
