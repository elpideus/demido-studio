# 61. Naming, tagging and finding sessions

Written 2026-12-14, for brief 4.21: sessions grouped, searched, and "named automatically and get tags assigned, to make
searching easier", with a search inside their contents that is off by default and said to be slower. What was not
known is how to ask a small model for a name and tags, and whether it can be told the tags the person has already.
How sure each line is: **Measured** (`core/dev/naming-trial.py`; the four test models, runtime b12977, temperature 0,
thinking off, the reply held to `{title, tags}`).

## The question

Fourteen first exchanges (cooking, an error in Python, a trip, a poem, pruning an olive tree in Italian, pensions, a
headache, a letter to a landlord, nginx, washing wool, two cameras, exercises, Hamlet, a migration), each with the words
a good title has one of and the tags that fit. Two ways of showing the model the conversation: **after it** (the
conversation as it is, with the question as the next message, so that what the runtime has read is used again), and
**fresh** (the first message and the beginning of its answer, fenced, on a context of its own, the question after).
Each without and with the person's tags listed ("Use one of them only when it fits"): eight of them, few fitting.

Good titles, and conversations with a fitting tag, of 14:

| Shown | Tags listed | Qwen3 0.6B | Granite 3.3 2B | Qwen3 1.7B | Qwen3 4B | All, of 56 |
|---|---|---|---|---|---|---|
| after it | no | 13, 13 | 9, 13 | 13, 13 | 12, 14 | 47, 53 |
| after it | yes | 11, 10 | 9, 12 | 10, 11 | 10, 13 | 40, 46 |
| **fresh** | **no** | **13, 14** | **12, 14** | **13, 13** | **14, 14** | **52, 55** |
| fresh | yes | 13, 11 | 8, 13 | 13, 13 | 12, 12 | 46, 49 |

- **Fresh, without the tags, is the best for every model but a tie** (Qwen3 0.6B and 1.7B name as many after it). It
  takes 97 to 270 ms on the graphics card.
- **The person's tags must not be listed.** Every model then reaches for them whether they fit or not: a broken boiler
  was "italian" for Granite and Qwen3 4B and "cooking" for Qwen3 0.6B, a poem about the sea "travel". The titles got
  worse with them too ("Cooking Inquiry" for the aubergines).
- Granite, shown the conversation itself, names the kind of talk and not its subject: "Poetry Request",
  "Question-Answer Session".
- Beyond the fitting ones the tags scatter ("fixed", "time-bound", "london" for Lisbon): 9 to 13 of about 40 for each
  model by my list, which is strict. They cost little: a tag that only one session has is one more word to find it by,
  and the window offers the most used ones.
- Seen in the titles, and mended by code: a title cut in the middle of a word by the length it was held to
  ("…tomatoes, andmo"), one written whole in capitals ("BOILER BREAKDOWN"), one in lower case, one that goes on to
  answer after a colon.

So (DECISIONS S13): asked fresh, the tags not listed, and a new tag matched by code to one in use when it is the same
word (its case, accents, hyphens and a plural's ending aside).

## Finding

No index is kept. What was said is read message by message when it is searched inside, as the brief has it ("slower"),
so nothing said is kept twice and nothing has to be kept in step. **Measured** (`TRIAL_MANY=20000
core/dev/sessions-trial.sh`, a development build, the command line's start included): over 20,000 messages of 250
words each in 518 sessions, a file of 29 MB, a search of titles, tags and groups took 38 ms, one inside 0.26 to 0.27 s,
and one inside for a word that is in nearly every session 0.73 s. An index (SQLite's FTS5) would answer sooner and
would find whole words and their beginnings only, not "boil" inside "parboiled"; at these sizes it is not needed.

## Tried for real

`core/dev/sessions-trial.sh`, eighteen made-up older sessions, the owner's models. Granite 3.3 2B, in a new session,
answered a question about a slipping bicycle chain and named it "Bike Chain Slipping Issue" (bike maintenance, chain
slipping, cog change) by itself. Qwen3 4B named 17 of the 18 older ones in 13.6 s from nothing loaded, and left the one
that was only "hi"; two of them, Lisbon and Norway, got the tag "travel" without being told of each other.

## What I do not know

- Whether the tags hold together over months: fourteen conversations say nothing of how many different words a model
  uses for one subject across hundreds. If they scatter too far, a second question ("is this one of these?") for each
  new tag is the next thing to try, one tag at a time, which is the form small models do best in (note 13).
- Languages other than English and Italian were not tried, and Italian on one conversation only: two of the four models
  wrote a broken Italian title for it ("Ulvoli e branche", "Come pottare un ulivo giovane").
