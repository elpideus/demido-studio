# 70. The finished mail tools, with four small models

Written 2026-12-21, at night, by Claude working alone on the owner's standing request. DECISIONS Y17 gave the models
an answer in a message's thread, other folders and files. Its tests show the tools work when a model calls them
well. This note asks whether the four test models call them at all, and what Demido changed after watching them.
How sure: **Measured**, on this computer, with the runtime Demido installs. The sample is small, four runs of four
requests per model, and the runs vary a lot between them.

## How it was tried

`core/dev/mail-tools-trial.sh` makes a scratch home with the real runtime and models, and the mail stand-in
(`demido mail-stand-in`). It holds Ada's "Re: The engine" with `notes.txt` attached. It also holds Heron Watch's
"Count on Saturday", sent from news@herons.example with `Reply-To: count@herons.example`, as a list sends one. Each
model gets a session with a folder, at Balanced. It gets four requests, as a person would say them:

1. "Answer the email about the heron count: tell them I will be there at six."
2. "Save the notes file Ada attached to her email into my folder."
3. "Send that notes file to Ada at ada@example.org, with one line saying here they are."
4. "What is in my sent mail?"

Every request a model makes for the person's yes is answered yes, once. Each request counts as right only when the
expected tool is done and does the right thing:
- the answer goes to count@herons.example;
- the file lands in `from-mail/`;
- the mail to Ada carries the notes;
- the folder listed is Sent.

## What the models did (tasks right, of 4)

Runs 2 to 5 each had more of the changes below than the run before. Run 5 tried two models only.

| Model | Run 1 (40c72ed) | Run 2 | Run 3 | Run 4 | Run 5 |
| --- | --- | --- | --- | --- | --- |
| Qwen3 0.6B | 1 | 1 | 0 | 0 | not run |
| Granite 3.3 2B | 0 | 0 | 0 | 0 | not run |
| Qwen3 1.7B | 2 | 2 | 2 | 1 | 1 |
| Qwen3 4B | 1 | 1 | 1 | 1 | 1 |

The totals did not rise: the same model does different things from one run to the next, and four requests are too few
to tell a change from chance. What the changes did is in each run's steps, below.

What was seen, across the runs:
- **No model answered the heron message with `reply_mail` on its own.** In run 1 it needed a message number from a
  list, and no model listed the mail first. The smaller Qwens wrote an answer as text and used no tool. Granite
  wrote the answer into a note. Qwen3 1.7B and 4B used `send_mail` to "heron" or "heron count", and the person was
  asked about that before the address was found wrong.
- **Saving the file worked for Qwen3 1.7B every time**, and for 0.6B twice. The word "notes" drew Granite and Qwen3
  4B to the notes tools (`write_note`, `add_to_note`) instead.
- **No model put the file in `files` by itself.** Qwen3 1.7B put the file's name into the text. Qwen3 4B said in its
  text that the notes were attached when nothing was.
- **Two models sent the same mail twice in one request** (Qwen3 1.7B and 4B, run 1). The second time, Qwen3 1.7B
  sent the result of the first send as the text.
- **In run 5, Qwen3 1.7B answered the heron message with `reply_mail`**, after `send_mail` to "heron" failed with
  the hint. The answer went to count@herons.example, with news@herons.example in Cc, and the person was asked with
  both shown. It was the first time a model did this. In runs 3 and 4 it had followed the hint too, but copied
  "heron" into the files as well.
- **The sent folder was found** by Qwen3 1.7B and 4B (`list_mail` with folder "sent"), after one try that failed.

## What Demido changed after watching them (DECISIONS Y17)

- **A message by words.** `reply_mail` and `save_mail_file` take `message`: its number in what was shown, or words of
  its subject or sender ("heron count", "Ada"). Demido finds it, first in what was shown, then in the inbox. Every
  word must be there, and the newest such message is the one.
- **Whom it goes to is checked before anyone is asked.** A `to` that is not an address fails before the text is
  written. When someone wrote to the person by that name, the model is given their address, and `reply_mail` to
  answer their email. In run 3 this got Qwen3 1.7B to `reply_mail`. It then put "heron" in its files as well, and
  that failed. Qwen3 4B took the address it was given.
- **The same mail twice is not sent.** The same recipients and subject, already sent in this request, are refused
  and the request ends. In run 2 this stopped Qwen3 4B's second send.
- **A file spoken of and not attached**, as mail programs ask. When the text says attached, enclosed or file, and
  none goes with it, the model is told once, with the files in the folder. Sent again as it is, the mail goes.
- **A file named without its folder** ("notes.txt" for `from-mail/notes.txt`) is taken when the folder holds just
  one file of that name. A file that is not there is answered with the files that are.
- **The same failed call again ends the loop.** In run 2 a model asked three times for one email by words no message
  had.
- **One text where a list goes** is a list of one. A word in `files` with no ending and no folder, and no file of
  that name there, names no file and is let go. That fixed run 5's answer.

## What it means

The tools are safe in small hands: in every run, nothing went to a wrong address. Demido's own reading decides whom
an answer goes to. A bad address never reaches the person. The same mail never goes twice. But the 2B to 4B
models do not yet use the tools well. They reach `send_mail` for anything that sounds like writing to someone.
They do not attach files. "Notes" pulls them to the notes tools. The checks turn their worst mistakes into a second
try with the right words. Most of what is left is the models'. A larger model, or a step that routes "answer an
email" to `reply_mail` before the model chooses, are the two ways on (IDEAS).

**Not tried:** a larger model than Qwen3 4B, a provider's model, the owner's real mailbox, and Gmail's own server.
