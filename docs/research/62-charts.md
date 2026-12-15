# 62. Charts in answers

Written 2026-12-14, for brief 4.5 ("markdown, Mermaid charts, and even custom elements that the model makes on the
spot"; the last is the apps of wave F, I14). What was not known: how to draw what a model wrote without trusting it,
and whether small models can write Mermaid at all. How sure each line is: **Read** (the projects' own pages, releases
and advisories, that day), **Measured** (here, on the four test models, runtime b12977).

## Drawing it

- **Mermaid** (MIT) is at 12.4.1 (2026-12-01). **Read**: its advisories name, in 2025 and 2026 alone, three ways for a
  label or a class to put code or HTML in the page, three for a chart's styles to reach what is around it, and three kinds
  of chart that could be made never to end, the last of them mended in 11.16.1 (2026-08-04). It must run in a page: it measures its words there. Its one-file build is
  5.8 MB. In Demido's window it would run on what a model wrote, beside the person's sign-in.
- **merman** 0.12.4 (MIT or Apache-2.0, 2026-12-12; the Zed editor draws its charts with it) is Mermaid written again in
  Rust, following 12.4.1. It runs in the core, reads strictly, has limits on size, work and time, and a form of its SVG
  with no script, no HTML, no animation and no outside address. Its ELK layout is EPL-2.0, which cannot be joined with
  GPL-3.0: it is a part of its own, and is left out.
- **Measured**, on 111 charts written by the four models: official Mermaid (in Chromium) drew 79, merman 78, and they
  agree on 110 of the 111. The one apart is a date without its zeros. Mermaid took 43 ms for a chart (the middle one),
  merman 2 ms at most. It puts 28 MB in the program (36 before its crates were built for size).

So the core draws them (DECISIONS L34), and the window shows a picture. A last wall of Demido's own takes out any
address that does not name the drawing's own parts: merman keeps the link of a `click`, which does nothing in a picture
and would be a link in a saved file.

Found while drawing: its SVG puts a state's name at the left of its box, and a timeline's lines in the colour of its
labels, which is the ground's; both put right in `charts.rs`.

## Can small models write it?

**Measured first, the bare models** (`temperature` 0.6, one answer each, twelve requests for a chart and six others):
told nothing, not one of 48 requests for a chart was answered with Mermaid. Told one line in the first message ("Asked
to draw a chart or diagram: write it in Mermaid…"), 47 of 48 were; but of the 111 charts they wrote that way, and with the line said only with
such a request, 33 could not be drawn, and Granite drew one when asked what a flowchart is.

What went wrong was nearly always the form, and the same few times over: a pie's rows as `rent 900`; brackets in a
label without quotes; a kind of chart that does not exist (`barChart`, `ERDiagram`); a chart that went on until it was
cut off. The line itself taught one mistake: its example of a label, `A["label"]`, came back as the rows of a pie.

**Then, an example of the kind asked for**, put after the request and only with one that asks for a chart (fourteen
requests of ten kinds and ten others, twice each):

| Told | Charts drawn, of 112 | After mending | Right kind | Charts nobody asked for, of 80 |
|---|---|---|---|---|
| one line, always | 62 | 81 | 77 | 25 |
| the kind's form, when asked | 94 | 100 | 103 | 4 |

(Eight of the twelve still missing were one request the first rule did not see as one: "Draw a flowchart of how to make
tea", for its "how to".)

**Mending** (`charts/mend.rs`): each rule is for one mistake seen in these answers, changes only the form, and is tried
only when a chart cannot be drawn as it is. Three more are for charts that can be drawn and would say something else
than was meant: `after buy paint` where the task has no id (Mermaid puts the rest of the plan in 1970), bars on an axis
that begins at the smallest of them (3 km drawn as nothing), `List<Book>` drawn as `List`.

## Through Demido

**Measured** (`core/dev/chart-trial.py`): each request asked through `demido ask` in a scratch home, each model first
tried on its use of tools as in real use (L30), the internet off; fourteen requests for a chart twice each, and ten others.

| Model | Answers with a chart, of 28 | Drawn | Mended | Right kind, with the request's words | Charts nobody asked for, of 20 |
|---|---|---|---|---|---|
| Qwen3 0.6B | 28 | 28 | 3 | 14 | 0 |
| Granite 3.3 2B | 28 | 23 | 6 | 18 | 0 |
| Qwen3 1.7B | 28 | 28 | 2 | 24 | 0 |
| Qwen3 4B | 28 | 26 | 6 | 24 | 0 |

Without the form (`tools.charts` off), one chart in 56 requests. No chart was written again in these runs: asked once more, the
models gave nothing that could be drawn either. Before tools were taken away from chart requests (L35), Granite reached for the calculator
or a schedule in 18 of 28 and drew 8.

## What I do not know

- Requests in other languages than English and Italian were not measured. The rule that finds a request for a chart
  knows words of six languages; a request it does not see gets no form, and the model then answers in words.
- A chart asked for in a turn that must first find something (the person's notes, the internet) was not measured.
- Models at a provider and programs (Claude Code, OpenCode) are told one line; not tried with a real one.
