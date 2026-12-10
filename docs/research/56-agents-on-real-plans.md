# 56. Agents on real plans

Written 2026-12-11, for wave 4's "Agents with a model each, all of section O (DECISIONS O15), O14's fresh context
first". Notes 20 and 21 measured choosing and copying work on short pieces given alone. This tries what Demido now
does in a real turn (DECISIONS O16 to O24), and the two trials as Demido itself runs them.

How sure each line is: **Tried** (the owner's computer, 11 December 2026, a scratch Demido on the work build with the
owner's models read-only, llama.cpp router mode, thinking off). Small numbers: direction, not a benchmark.

## 1. The trials, as Demido runs them

Note 20's choosing trial and note 21's copying trial, ported into Demido (`demido agents try <model>`,
`POST /api/v1/agents/trial`), each run once per model and kept with its facts:

| | Qwen3 0.6B | Granite 2B | Qwen3 1.7B | Qwen3 4B |
|---|---|---|---|---|
| Chose right, listed / moved (of 18) | 9 / 5 | 17 / 14 | 14 / 9 | **17 / 17** |
| May choose (16 of 18 both ways) | no | no | no | **yes** |
| Copying tasks right, fresh (of 10) | 5 | 4 | 8 | **9** |

Both trials together took 7 to 9 s a model, loading included. Note 20 had Granite at 17 both ways; moved, it is 14
here, so the trial would not let it choose. Copying is one task better for three of four than in note 21 (5, 3, 7,
8): a newer runtime and Demido's own instructions around the task.

## 2. Fresh context on real plans (O17)

`core/dev/agents-plan-trial.py`: a session talks about a week in Lisbon for two turns, then gets five requests in
turn, each with a plan the trial says yes to with fixed steps, so every model does the same tasks. The first task
of each is copying work with an answer that can be checked (sort five fruits one a line; count the ERROR lines of a
log; rewrite three dates as YYYY-MM-DD; four names on one line; drop the duplicates of a list). Once with
"Copying work on a fresh context" off, once on. A tool that changes something is refused, as nobody watches.

| First task right (of 5) | Qwen3 1.7B | Qwen3 4B |
|---|---|---|
| In the conversation | 1 | 2 |
| Fresh | 2 | **3** |
| Called copying work (O16) | 5 of 5 | 5 of 5 |

Fresh is one better for both, as note 21 found on short tasks. The misses are mostly the shape, either way: a
numbered list ("1. Ana, Bo, Cleo, Dev"), commas where lines were asked for, the dates with a sentence around them,
the fruits left in their order. In the live runs below, some answers begin with the plan's own line, echoed ("1.
Sort the fruits alphabetically: apple, …", "1. [now] Clean the list…", then the answer): the task is put to the
model with the plan listed and the current one marked (L-section), and small models copy that. How a task is put is
where the next gain is, measured per model as L30's wording was. Twice on a fresh context the model reached for a
tool to count or tidy rather than doing it ("The tool could not count the ERROR lines…"); in the conversation it
never did. Qwen3 4B on a fresh context also asked to save a note for "Write one sentence about what was done", which
is why the trial now refuses such questions.

Decided from it: the fresh context stays on by default (O17).

## 3. Choosing, live (O19, O22, O23)

One plan (the fruits and amounts, three tasks) with choosing on, on the owner's models (six on the roster, quickest
first by size: Qwen3 0.6B the fastest, Qwen4 35B the most careful):

- **Qwen3 4B** (passed choosing) called the sort and the sentence copying work and the sum thinking work, and
  chose Qwen3 0.6B for both copying tasks, which note 20 counts right. Qwen3 0.6B was loaded beside it (the plan
  took 13 s) and wrote the sort as "1. Sort the fruits alphabetically: apple, banana, …": the fastest model copies
  worse, as note 21 measured. So a model's choice is now held to the copying trial too (O19): run again, the choice
  was given back ("Qwen3 4B chose Qwen3 0.6B, but on its trial it got 5 of 10 copying tasks right, Qwen3 4B 9"),
  and Qwen3 4B wrote the five fruits one a line, right.
- **Granite 2B** (did not pass) called all three tasks copying work, the sum and the sentence too. Demido's rule
  (O22) gave them to Qwen3 0.6B, which copies at least as well as Granite on its trial (5 against 4): loaded beside
  it, the plan took 10 s; the sort came back numbered, on one line with commas, the shape Granite itself often
  gets wrong (note 21).

What it suggests: on models of this size the useful part of agents is still the fresh context (O17). Handing
copying work to the fastest model helps only the weakest; a model choosing among others adds nothing while the
fastest is the worse copier, and is held back by the trial when it would. A pair where the fast model copies well
(a newer small model beside a large one) is what O19 and O22 are for, and the trials will say so when one comes.

- **In the window**, on the Qwen3 4B session: a plan for "clean this list and say how many colours are left", with
  Qwen3 1.7B chosen for the first task in the plan before saying Go. The task ran on it, on a fresh context, and says
  "on Qwen3-1.7B-Q8_0 · chosen by you · fresh context"; the second, called thinking work, stayed with Qwen3 4B.

Not tried: a model elsewhere for agents (O24), a picture with copying work (O21), and a swap with real models (the
stand-in tests cover both ways).
