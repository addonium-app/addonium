# Developer guide

- **[Product spec](spec.md)**: what we are building and why. Start here.
- **[Roadmap](roadmap.md)**: milestones, mirrored as [GitHub milestones](https://github.com/addonium-app/addonium/milestones).
- **[Architecture overview](architecture.md)**: crate map, dependency direction, shell security.
- **[Local development setup](setup.md)**: prerequisites and everyday commands.
- **[Testing](testing.md)**: unit tests, fixtures, real-install tests, fuzzing.
- **[WoW install layout](game-installs.md)**: how installs and game versions are discovered (observed behaviour).
- **[Architecture decisions](adr/index.md)**: accepted ADRs. Do not work against them without a superseding ADR.

## Planned pages

- [ ] CI: the macOS release workflow on GitHub Actions (#7; the [CI page](ci.md) covers the
  checks, the ruleset and docs publishing)
- [ ] Signing and notarization: Developer ID, certificate expiry and renewal, secrets by name (the
  [updates](signing.md) part is written)
- [ ] Release process (GitHub Releases, website deploy for the updater manifest)
- [x] Source client notes: in [Architecture](architecture.md#source-clients) (CurseForge, Wago,
  WoWInterface; GitHub when it lands)
- [ ] Battle.net / Agent integration notes (undocumented behaviour, observed via traffic capture)

New to the project? Read [CONTRIBUTING.md](https://github.com/addonium-app/addonium/blob/main/CONTRIBUTING.md) first.
