# ADR-0006: macOS first, cross-platform stack

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
The maintainer's primary platform is macOS, where existing tools (and Battle.net itself) are weakest.
Windows has more users, and Linux users run WoW under Wine.

## Decision
Ship v1 for macOS only, on Tauri 2 + Rust + Svelte/TS. Keep platform-specific code (paths, keychain,
process control, Battle.net invocation) behind traits in the relevant crates from day one.

## Consequences
- The Windows and Linux ports mostly mean implementing those traits plus their signing and packaging.
- CI needs Linux runners for lint/test/docs and a macOS runner for release builds (GitHub Actions, ADR-0011; originally Codemagic).

## Alternatives considered
- **Electron:** heavier, and the maintainer wants to learn Rust.
- **Native Swift:** not portable.
