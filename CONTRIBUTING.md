# Contributing to Addonium

Thanks for your interest! A few rules keep the project healthy.

## Issues first

Open or find an issue before starting work, so we can agree on the approach before you write code.
Typo fixes are the exception. Use the issue forms: bug, feature, or integrator request for addon
authors. Security problems go through [SECURITY.md](SECURITY.md), never a public issue.

## Branches and pull requests

- Branch from `main` as `<issue-number>-short-slug`, e.g. `42-toc-bom-handling`.
- Open a pull request that links its issue (`Closes #42`). PRs are squash-merged.
- Keep PRs small and focused on one logical change.
- Run `pre-commit install` once after cloning. Its gitleaks hook blocks commits that contain secrets
  such as API keys or tokens.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/): `feat:`, `fix:`, `docs:`,
`refactor:`, `test:`, `chore:`, `ci:`. Use the imperative mood and keep the subject to 72 characters
or fewer. The PR title becomes the squash commit subject, so it must follow the same format.

## Docs go with the code

Any change to behaviour, configuration, a TOC field, a UI flow or the build updates the relevant
page under `docs/` **in the same PR**. There is no "docs later". The site has three audiences:
`docs/users`, `docs/integrators` and `docs/developers`. Keep them separate.

## Before marking a PR ready

`cargo fmt --check`, `cargo clippy -- -D warnings`, the tests, `cargo deny check`, `svelte-check`,
`eslint` and `mkdocs build --strict` must all pass. CI runs the same checks on every pull request.

## Ground rules

The product spec and the architecture decision records live in `docs/developers/`. `CLAUDE.md`
lists the project's hard rules: never execute Lua, never modify game files, never handle Battle.net
credentials, keys only in the Keychain, no telemetry, among others. PRs that break them won't be
merged. To change an accepted decision, propose a superseding ADR.

## Licence and conduct

By contributing you agree that your contributions are licensed under the [Apache-2.0](LICENSE)
licence. Everyone taking part is expected to follow the [Code of Conduct](CODE_OF_CONDUCT.md).
