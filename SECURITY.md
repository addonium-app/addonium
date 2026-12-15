# Security policy

## Supported versions

Only the **latest release** of Addonium receives security fixes. The built-in updater keeps you on
it; if you've turned updates off, please update before reporting.

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Report them privately instead:

- **Preferred:** [GitHub private vulnerability reporting](https://github.com/addonium-app/addonium/security/advisories/new)
- **Email:** [security@addonium.app](mailto:security@addonium.app)

Please include what you found, how to reproduce it, the Addonium and macOS versions, and the impact
you expect. Never include real API keys or tokens; use dummy values.

We'll acknowledge your report, keep you updated while we investigate and fix it, and credit you in
the advisory unless you'd rather stay anonymous.

## Scope

Areas we especially care about:

- Handling of API keys and tokens (Keychain storage, redaction, leaks into logs, files or sync snapshots)
- Installing addons: archive extraction, path traversal, writes outside `Interface/AddOns`
- Self-update: signature verification and update manifest handling
- Parsing of TOC and SavedVariables files (these must never execute code)
- Communication with Battle.net and the Blizzard Agent

Vulnerabilities in CurseForge, Wago Addons, WoWInterface, GitHub, Battle.net or the game itself
should be reported to those vendors directly.
