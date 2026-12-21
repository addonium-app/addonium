# Architecture decision records

| ADR | Title | Status |
|---|---|---|
| [0001](0001-byo-keys-no-proxy.md) | Bring-your-own API keys, no proxy | Accepted |
| [0002](0002-orchestrate-battlenet.md) | Orchestrate Battle.net, never patch game files | Accepted |
| [0003](0003-per-machine-json-snapshots.md) | JSON snapshots per machine for sync | Accepted |
| [0004](0004-developer-id-distribution.md) | Developer ID distribution, not Mac App Store | Accepted |
| [0005](0005-savedvariables-as-data.md) | SavedVariables parsed as data only | Accepted |
| [0006](0006-macos-first.md) | macOS first, cross-platform stack | Accepted |
| [0007](0007-github-primary-forge.md) | GitHub as primary forge | Accepted (manifest location superseded by 0008) |
| [0008](0008-updater-endpoint-own-domain.md) | Updater endpoint on our own domain | Accepted |
| [0009](0009-sqlite-library.md) | SQLite through rusqlite, with our own migration runner | Accepted |
| [0010](0010-source-clients.md) | Source clients | Accepted |
| [0011](0011-macos-builds-on-github-actions.md) | macOS release builds on GitHub Actions | Accepted |
| [0012](0012-gitlab-and-tukui-sources.md) | GitLab Releases and Tukui as sources | Accepted |
| [0013](0013-atomic-addon-installs.md) | Atomic addon installs | Accepted (rollback storage partly superseded by 0014) |
| [0014](0014-keep-previous-version-for-rollback.md) | Keep the previous version for rollback, per source | Accepted |
| [0015](0015-write-wtf-on-explicit-user-action.md) | Write to `WTF` only on an explicit user action | Accepted |
| [0016](0016-sync-between-computers.md) | Syncing the setup between computers | Proposed |

New ADRs use the [template](template.md) and are numbered sequentially. To change an accepted
decision, write a new ADR that supersedes it; don't edit the old one.
