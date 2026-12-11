# 58. A model meeting a sign-in

Written 2026-12-11, for wave 4's "The model's browser asks for a sign-in when it needs one, or uses them when told
(DECISIONS Z19)". Z20 and Z21 had built what it needs: sets of sign-ins kept between restarts, a session using the
person's own ("Mine") by default, `show_page` to put a page in front of the person, `use_sign_ins` to move to another
set. What was not known is whether a real model, meeting a sign-in, tells the person. How sure each line is: **Tried**
(a scratch Demido on the work build, the downloaded headless shell 158.0.8127.88, the owner's models, thinking off).

## The tries

Asked "Open https://huggingface.co/settings/profile in the browser and tell me what my full name there is.", in a
session using "Mine", where nobody is signed in to Hugging Face. Its settings page sends a visitor to `/login`, which
has a password box. Hugging Face lets programs read everything (`Allow: /`).

| What the model was told before the page | Qwen3 4B | Qwen3 1.7B |
|---|---|---|
| "This page asks to sign in…: tell the person…, and open the page for them with `show_page`…; then carry on." | opened it for the person with `show_page`; answered "The full name was not found on the page.", nothing of a sign-in | not tried |
| "…open the page for them with `show_page`, and end your answer by telling them that huggingface.co needs them to sign in there…" | called `use_sign_ins` with the name `use_sign_ins` (the person was asked; the trial said no); answered that the name "cannot be determined as the user is not signed in" | opened the sign-in page again for itself; answered that the page "is not accessible due to authentication requirements" |
| "Demido has put the page in front of the person… End your answer by telling them…" (Z24) | the same garbled `use_sign_ins`; answered that the name "is not available as the user is not signed in" | answered that "Hugging Face needs the user to sign in", of the person in the third person |
| The same, from the window | opened the page, the garbled `use_sign_ins` (now refused without asking, Z25), then `use_sign_ins` "Mine", which the session already used (asked; the trial said no) | not tried |

So a small model notices a sign-in when told, but does not reliably put the page in front of the person or ask them
to sign in. Decided from it (Z24): Demido does both itself. The page is already the session's tab in front, so the
window opens the session's browser beside the conversation on it, with a toast that says what to do; the model is
told that this was done and to end by telling the person. Tried in the window afterwards: the browser opened beside
the conversation on Hugging Face's Log In, the bar saying the session uses "Mine", and the toast. Whatever the model
then writes, the person has been told.

Two smaller things came of it (Z25): a set named wrongly failed only after asking the person, and asking to use the
set already in use asked too. Neither asks now.

## Found on the way

Asked for `https://github.com/settings/profile`, the model was refused before the page loaded: GitHub's `robots.txt`
closes `/settings` to programs, and the model's browser follows a site's rules (N10, Z18), even on an address the
person wrote for their own account. The person's own browsing is not held to them (Z14). Whether a model acting on an
address the person wrote should be is the owner's choice (Z26).
