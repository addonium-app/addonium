# ADR-0010: Source clients

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
M2 makes Addonium's first network calls: to CurseForge, Wago Addons, WoWInterface and GitHub, each
with the user's own credentials (ADR-0001). Several constraints apply together:

- **Hard rules:** keys only in the Keychain and never in logs or errors (5); no proxy (4); respect
  withheld distribution (6); no calls the user didn't ask for (8).
- **CurseForge's API terms prohibit caching its data.** Keys are personal and non-transferable.
- **Sources fail independently**, with their own rate limits (GitHub: 60 requests/hour without a
  token).
- **CI must never call live APIs.** Recorded responses can't be committed (`CLAUDE.md`).

## Decision
1. **One HTTP stack.** `addonium-sources::Http` wraps reqwest 0.13 with rustls. It's the same
   dependency tree as the Tauri updater, so nothing is compiled twice. It uses the `ring` crypto
   provider: the one the updater installs, and lighter than aws-lc-rs. rustls marks it deprecated
   because it lacks post-quantum key exchange, which we accept for now. Timeouts are 10 s to
   connect and 30 s per request. The User-Agent is neutral (`Addonium/<version>
   (+https://addonium.app)`), with no personal data.
2. **Per-source pacing and retries.** Each client has a `Policy`: a minimum gap between requests,
   and retries on 429/5xx and connection errors with exponential backoff that honours
   `Retry-After`, capped. 401/403/404 aren't retried. A failing source only degrades itself.
3. **Keys can't leak by accident.** A `Secret` type has a redacted `Debug`, no `Display` and no
   `Serialize`, and is exposed only to build its own source's auth header. Every error message is
   passed through `redact()` and server detail is truncated. Tests use a server that echoes the
   key back.
   **Redirects are followed only within the source's own origin** (same scheme, host and port,
   at most 5 hops). Keys travel in custom headers, which HTTP clients keep across hosts, so any
   other redirect stops and becomes an error. Downloads from CDNs use requests without the key.
4. **No persisted source API data.** Only what the user decides is stored: which source and project
   an addon maps to, the channel, and the confirmation (#94). Release information is fetched when
   the user checks and kept in memory only. This follows CurseForge's terms and keeps us honest
   about freshness.
5. **Calls only on user actions in M2:** verifying a key, matching during onboarding, and the
   Addons pane's **Check sources**. Automatic checks for addon updates, if any, are a later,
   opt-in decision (compare the app-update setting, spec §9).
6. **Testing:** unit tests run against a local mock server (`wiremock`) with **synthetic**
   responses. Opt-in live tests read keys from 1Password at run time and are never part of CI.

## Amendment (2026-12-15, #109)
Decision 2's "minimum gap between requests" made a scan wait on every per-addon lookup (Wago:
one per second). It is replaced by a **rolling window**: each source allows `burst` requests per
`window`. Requests within it go out at once and may run concurrently (Wago: 50 per 60 s, below its
documented 60 per minute; CurseForge and WoWInterface: 10 per second). Retries, backoff and
`Retry-After` are unchanged, and a 429 still backs off. Matching gathers from the sources
concurrently and runs per-addon lookups with bounded concurrency.

## Amendment (2026-12-16, #93)
Decision 5 limited source calls to user actions in M2. Onboarding now offers **Check for addon
updates when Addonium starts** as an explicit choice. It is **opt-in**: unchecked until the user
ticks it, like every automatic action (maintainer decision), and changeable in Settings, so it
stays within hard rule 8. Nothing else calls sources unprompted.

## Consequences
- Adding a source means implementing `SourceClient` on top of `Http`; pacing, retries and redaction
  come for free.
- Every check refetches release data, so responses are slower than with a cache, but always current
  and within the sources' terms.
- If an attacker controls a source's responses they can't learn the key from our errors, logs or
  UI.
- Post-quantum TLS is deferred; switching to aws-lc-rs later changes one function.

## Alternatives considered
- **A cache of source responses:** faster, but prohibited by CurseForge's terms and a source of stale
  data.
- **Separate HTTP stacks per source (or `ureq`):** duplicate TLS code and inconsistent behaviour.
- **aws-lc-rs as the crypto provider:** post-quantum support, but a heavy C build and a second
  provider next to the updater's.
- **Recorded live responses as test fixtures:** convenient, but they'd put source data in a public
  repository; ruled out in `CLAUDE.md`.
