# ADR-0004: Developer ID distribution, not Mac App Store

- **Status:** Accepted (build platform superseded by ADR-0011)
- **Date:** 2026-12-15

## Context
The app writes into `/Applications/World of Warcraft`, starts Battle.net with arguments, and talks to
the Agent on localhost. The Mac App Store sandbox makes all of that painful, and App Review is
unpredictable for a tool that drives another vendor's launcher.

## Decision
- Distribute a signed and notarized `.dmg` outside the App Store.
- Sign with a **Developer ID Application** certificate under the organisation's Apple Developer account (D-U-N-S already available). Use hardened runtime, `notarytool` with an App Store Connect API key, and staple the ticket.
- Self-update through the Tauri updater, verified with our own updater keypair (`tauri signer generate`). The private key and its password live in CI secrets with an offline backup.
- ~~Build, sign and notarize on Codemagic (cloud macOS).~~ Superseded by ADR-0011: releases build on GitHub Actions' free macOS runners.

## Consequences
- No App Store discovery.
- Losing the updater private key strands installed copies; rotate it only via an update signed with the old key.
- Windows signing is decided later: Azure Artifact Signing if the organisation passes eligibility, otherwise an OV certificate on a hardware token or cloud HSM.

## Alternatives considered
- **Mac App Store:** sandbox friction and review risk.
- **Unsigned builds:** Gatekeeper blocks them; unacceptable for end users.
