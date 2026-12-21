# Addonium

**One World of Warcraft addon manager for CurseForge, Wago Addons, WoWInterface, GitHub Releases and
Tukui, with a launcher that works with Battle.net instead of around it. Built for macOS first.**

[![Latest release](https://img.shields.io/github/v/release/addonium-app/addonium?include_prereleases&sort=semver&label=release)](https://github.com/addonium-app/addonium/releases)
[![CI](https://github.com/addonium-app/addonium/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/addonium-app/addonium/actions/workflows/ci.yml)
[![Docs](https://github.com/addonium-app/addonium/actions/workflows/docs.yml/badge.svg?branch=main)](https://docs.addonium.app)
[![Platform: macOS 13+, Apple Silicon](https://img.shields.io/badge/platform-macOS%2013%2B%20%C2%B7%20Apple%20Silicon-lightgrey)](#platforms)
[![Licence: Apache-2.0](https://img.shields.io/badge/licence-Apache--2.0-blue.svg)](LICENSE)

> [!NOTE]
> **Preview.** Addonium is usable but young: expect rough edges, and keep your own backup of
> anything you can't lose. See [Status](#status) for what works today, and the
> [roadmap](https://github.com/addonium-app/addonium/milestones) for what's next.

## Status

The latest preview is on the [Releases page](https://github.com/addonium-app/addonium/releases):
a signed and notarized `.dmg` for Apple Silicon Macs.

**Working in the preview (0.1.4):**

- **Setup** connects your sources: CurseForge and Wago with your own API keys, WoWInterface with
  no key, and GitHub Releases with no key (a token raises the rate limit). Keys are checked as you
  add them and kept in the macOS Keychain. You can also import your keys from instawow. Tukui
  (ElvUI and Tukui, with the Tukui team's permission) needs nothing.
- **Finds your game:** every installed game version, test realms included.
- **Your addons, per game version:** related folders grouped into one addon, with version and
  dates, and a search box.
- **Where each addon comes from:** matched to its project by file fingerprints and TOC fields.
  You confirm one at a time, or all sure matches at once.
- **Switching from another manager:** imports what WowUp, WowUp-CF, instawow, the Wago App or the
  CurseForge app know about your addons, only if you allow it.
- **Update checks** for confirmed addons when you ask, or when Addonium starts if you turn that
  on.
- **Beta and alpha releases** per addon, where the source offers them, and **pinning** an addon
  to its version.
- **Updating addons:** **Update** for one addon, **Update all** for a game version. Downloads are
  checked for size and hash where the source lists them. Folders are swapped atomically, and an
  update interrupted by a crash is undone at the next start. An update that would remove folders
  asks first and moves them to the Trash. **Update all game versions** does every game version at
  once. An addon whose files were changed can be replaced with its latest release, after you
  confirm.
- **Missing dependencies:** an addon that needs another one that isn't installed is flagged.
- **Rollback:** **Roll back to** the release you had before, downloaded again from the addon's
  source. For sources that keep only their newest release (Wago, WoWInterface, Tukui), Addonium
  can keep the previous version on disk if you turn that on for the source.
- **Removing addons:** to the Trash, after you confirm.
- **WTF backups** before updates, rollbacks and removals, rotated to the number you keep, and
  **restoring** one from Settings, after backing up the current one.
- **Addonium → Settings…** (⌘,) in the menu bar.
- **Addonium's own updates:** an optional check, chosen during setup. Installing always waits for
  you.

**Coming next:** 0.1.5 makes the addon lifecycle as solid as possible: search, browse and install
new addons, changelogs, installing missing libraries, and choosing which game versions are
checked at startup. 0.1.6 brings syncing between computers and more importers. The launcher
(Battle.net and patch status) and news follow. See the
[roadmap](https://docs.addonium.app/developers/roadmap/).

## Why

If you use addons from several sites, you probably run several managers. Addonium brings them
together in one app and adds the things players on macOS keep missing:

- **All your sources in one place:** CurseForge, Wago Addons, WoWInterface, GitHub Releases, Tukui
  and, later, GitLab Releases, in the order you prefer.
- **Adopts what you already have:** finds your WoW installs and existing addons, matches them to
  their sources and asks you to confirm before taking over.
- **Safe updates:** atomic installs, one-click rollback, and a backup of your `WTF` settings before
  every update batch.
- **Launcher:** launches each game version through Battle.net, shows patch status, and notices
  when the Blizzard Agent stops responding so you can restart it with one click.
- **News:** headlines from WoW news sources, filtered per game version, linking to the originals.
- **Moving computers:** each machine exports a snapshot to a folder you choose (Dropbox, iCloud,
  Syncthing, …) that another machine can import.

These are the v1 goals from the [product spec](docs/developers/spec.md). [Status](#status) says
which ones are done.

## Principles

- **Your keys, your calls.** You use your own API keys. They're stored only in the macOS Keychain,
  and every request goes straight from the app to the source. There is no Addonium server.
- **No telemetry.** The app sends nothing anywhere except the requests your actions need, plus
  an optional daily update check that you choose during setup. Updates install only when you say so.
- **Hands off the game.** Addonium never modifies game files and never sees your Battle.net
  login. It writes inside `Interface/AddOns` and its own backups, and changes your `WTF` settings
  folder only when you ask it to (restoring a backup), after backing it up first.
- **Addon data is data.** TOC and SavedVariables files are parsed, never executed.
- **Respect for authors.** If an author has turned off third-party distribution on a site, Addonium
  never downloads the addon from there. It offers the addon from another source the author
  publishes to, or links to the author's page.

## Platforms

macOS first, **Apple Silicon only** (Intel Macs aren't supported), distributed as a signed and notarized app outside the Mac
App Store. Windows and Linux come later; the code is structured so they can follow.

## Documentation

Full documentation lives at **[docs.addonium.app](https://docs.addonium.app)** (source in [`docs/`](docs/)):

- **[Players](https://docs.addonium.app/users/):** installing, connecting sources, daily use.
- **[Addon authors](https://docs.addonium.app/integrators/):** how matching works, and the TOC
  fields that make your addon match reliably.
- **[Contributors](https://docs.addonium.app/developers/):** spec, architecture decisions, build
  and release.

## Building from source

See [Local development setup](docs/developers/setup.md). In short: Xcode Command Line Tools,
`rustup`, Node 26, then `npm ci && npm run dev`.

## Contributing

Issues and pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first and
open an issue before starting larger work. Everyone taking part follows the
[Code of Conduct](CODE_OF_CONDUCT.md). Report security problems privately as described in
[SECURITY.md](SECURITY.md).

## Licence

Licensed under the [Apache License 2.0](LICENSE).

Addonium is not affiliated with or endorsed by Blizzard Entertainment, CurseForge/Overwolf, Wago or
WoWInterface. World of Warcraft and Battle.net are trademarks or registered trademarks of Blizzard
Entertainment, Inc.
