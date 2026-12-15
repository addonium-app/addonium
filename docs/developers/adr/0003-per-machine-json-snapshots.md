# ADR-0003: JSON snapshots per machine for sync

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
Users want addon state on several machines. Putting a live SQLite DB in Dropbox, OneDrive or iCloud
leads to corruption: files copied mid-write, WAL files ignored, conflicted copies.

## Decision
- The live DB stays local.
- Each machine atomically writes `state-<machine-uuid>.json` into a user-chosen sync folder.
- Import is "pick a machine and replace (with preview)". After that, the importing machine *follows* the source and can resync with one click, in Mirror or Merge mode.
- Snapshots carry portable state only, never paths, caches or secrets.

## Consequences
- No merge or conflict logic in v1; each file has exactly one writer.
- Works with any sync client and needs no OAuth.
- Follow metadata stays local, so follow chains don't propagate.

## Alternatives considered
- **SQLite in the sync folder:** corruption risk.
- **One shared file with record-level merge:** conflict-prone and complex for v1.
- **Native cloud APIs:** OAuth and verification overhead; deferred.
