# ADR-0002: Orchestrate Battle.net, never patch game files

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
Open-source NGDP/TACT/CASC implementations exist and could patch the game directly. Doing so would
write proprietary game data, risk corrupting a 100 GB install, and widen the Terms of Service
exposure. Authentication through the launcher is undocumented, and reimplementing it risks
account flags.

## Decision
The app only sends commands to Blizzard's own components:
- Launch through `Battle.net --exec="launch <product>"`.
- Read patch status and trigger updates through the Blizzard Agent's localhost HTTP API, learned by observing Battle.net ↔ Agent traffic, not by decompiling.
- Never write CASC data, `.build.info` or game binaries. Never handle Battle.net credentials.

## Consequences
- Battle.net must be running (hidden) to launch with auto-login.
- The Agent API is undocumented and may change; isolate it behind a trait and degrade gracefully.
- An Agent watchdog (probe + restart) becomes a first-class feature.

## Alternatives considered
- **Own NGDP patcher:** rejected; it modifies proprietary data and risks corrupting installs.
- **Direct `.app` launch:** kept as a manual fallback only, because it loses auto-login.
