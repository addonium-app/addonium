# Test fixtures

Real-world samples used by parser and matching tests (`toc`, `svparse`, fingerprinting). Rules:

- **Add a fixture for every parser bug** you fix, next to a test that fails without the fix.
- **Record provenance and licence.** Addon files belong to their authors. Each fixture folder
  carries a `SOURCE.md` saying where the files came from (addon, version, URL) and under which
  licence they may be redistributed. If redistribution isn't allowed, write a minimal synthetic
  equivalent instead.
- **No personal data.** Strip account names, character names, realms and Battle.net identifiers
  from anything copied out of `WTF/`.
- **Keep it small.** Only the files a test needs; no large binaries.
- **No recorded API responses.** Network-client tests use synthetic fixtures (see `CLAUDE.md`).
  Recorded responses may live under `local/` during prototyping only and are deleted before commit.

Layout (grows with M1):

```
fixtures/
  toc/            TOC files, one folder per case
  addons/         synthetic AddOns folders for grouping (one folder per case)
  installs/       trimmed WoW install trees (.build.info, .flavor.info, Interface/AddOns)
  sources/        synthetic API responses for source clients (never recorded ones)
  importers/      synthetic records of other addon managers (WowUp, …)
  savedvariables/ SavedVariables samples (post-v1 upload action)
```
