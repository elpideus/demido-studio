# 54. Keys and programs: the locked vault, and what was left of Claude Code and OpenCode

Written 2026-12-10, for wave 4's "Keys and providers: the locked vault for servers; OpenCode's leftovers (U25)" (the
owner's order of 2026-12-04). Each line says whether it was **Tried** on this computer or **Read** in the maker's own
source or manual, with the version.

## The vault locked on a server (DECISIONS U41 to U43)

Research note 05 (sections 2.5 and 4.6) had the plan: on a server with no keyring, the file of keys is encrypted, and
unlocked by a passphrase (Argon2id), or by systemd with a credential sealed to the computer's TPM; what needs a secret
waits until then. Note 05 named the `age` crate; Demido seals the file itself instead, with what it already holds
(aws-lc-rs's AES-256-GCM, under rustls; argon2 0.6.0, already used for the sign-in password, F25), because the file
needs two ways in at once (a passphrase and systemd), and age allows only one recipient where a passphrase is one.

- **Read** (`systemd-creds(1)`, `systemd.exec(5)`, systemd 262): `systemd-creds --user encrypt` (since 256) seals a
  credential for the person's own service manager, bound to the user and the machine, with the TPM2 and/or the host's
  secret (`--with-key=auto`). A per-user unit's `LoadCredentialEncrypted=NAME`, with no path, looks in
  `$XDG_CONFIG_HOME/credstore.encrypted/` and the like, and **a credential that is not there is not an error**.
- **Tried**: a credential sealed with `--user` on this computer (TPM2 present) was given to a unit started with
  `systemd-run --user -p LoadCredentialEncrypted=…`, in `$CREDENTIALS_DIRECTORY`, readable only by the unit; a unit
  asking for a credential that does not exist started all the same. Then the whole of it through Demido
  (`core/dev/vault-lock-trial.sh`): locked with a passphrase, started again locked, a wrong passphrase refused, the right
  one taking, a server started by systemd with the credential unlocked as it started, one started otherwise locked.
- **Tried**: argon2 unoptimised (a development build) took several seconds for one passphrase at 64 MiB and three
  passes; built optimised, under a second. The workspace builds argon2 optimised even in development.

## Stopping Claude Code's turn on every system (U44)

- **Read** (`@anthropic-ai/claude-agent-sdk` 0.3.341, `sdk.mjs`): the SDK ends a turn with a line on Claude Code's
  standard input, `{"type":"control_request","request_id":…,"request":{"subtype":"interrupt"}}`, and Claude Code
  answers with a `control_response` and the turn's `result`. Nothing in it depends on the system. Demido sent SIGINT,
  which Windows does not have, so there the program was ended and the turn's end lost.

## OpenCode 2.5's levels of thinking (U45)

- **Read** (OpenCode 2.5.1, `packages/cli-rs/crates/acp/src/config_option.rs`; OpenCode 2 is written again in Rust):
  over ACP a session's options are its model, an `effort` of the category `thought_level` (only when the session's
  model has levels: its "variants", with `default` among them), and its mode. `session/set_config_option` with
  `configId: "effort"` sets it; setting the model answers with the options for the new model.
- **Tried** (OpenCode 2.5.1, Demido's own copy on a scratch server): reading each model's levels while listing, by
  making each the session's model in turn, took 1.8 s for 353 models (7 free ones, and OpenRouter's once a made-up
  key was given); 252 had levels of their own (`low, high, max`; `minimal … xhigh, max`; `none, high`).

## OpenCode signed in to providers (U46)

- **Read** (OpenCode 2.5.1, `crates/acp/src/service.rs`): ACP's only way to sign in is to tell the client to run
  `opencode auth login` in a terminal. **Read** (`crates/cli/src/commands/auth.rs`): `auth login` asks for an API key
  only in a terminal, and needs one for a code to paste; `auth import` takes credentials that `auth export` printed.
- **Read** (`crates/api/src/generated/methods.rs`, `crates/api-types`): its server's API has the integrations and their
  ways in (`GET /api/integration`), a key (`POST /api/integration/:id/connect/key`), a sign-in in the browser
  (`POST …/connect/oauth` with a method's id: an attempt with its page, its words, `mode` `auto` or `code`, and `paste`;
  then `GET …/connect/oauth/:attempt`, `POST …/:attempt/complete` with the code, `DELETE …/:attempt`), and
  `DELETE /api/credential/:id`.
- **Tried**: `opencode serve --hostname 127.0.0.1 --port N` prints where it listens and a password, and takes HTTP
  basic authentication as `opencode` with it; it ignored SIGTERM (Demido ends its children with SIGKILL). The
  integrations come a moment after it starts, once its plugins have said them (338 of them, 0.7 s through Demido); a
  made-up OpenRouter key was taken (204) and listed as a sign-in, then taken away; OpenAI's browser sign-in began (an
  attempt with OpenAI's page, ending by itself, a pasted address accepted) and was cancelled. Nothing was sent to a
  provider.

## A Claude plan's limit before Claude Code has run (still not built)

- **Read** (the stream Claude Code writes, U21): the plan's limit is in `rate_limit_event`, which Claude Code says
  while it answers a turn. Asking for it otherwise means reading Claude Code's login and asking Anthropic with it,
  which Demido never does (U15), or running a turn, which spends the plan. So the card says it after the first turn.
