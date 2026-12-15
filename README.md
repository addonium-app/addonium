# Addonium

**One World of Warcraft addon manager for CurseForge, Wago Addons, WoWInterface and GitHub Releases,
with a launcher that works with Battle.net instead of around it. Built for macOS first.**

[![Licence: Apache-2.0](https://img.shields.io/badge/licence-Apache--2.0-blue.svg)](LICENSE)

> [!NOTE]
> **Early development.** Addonium is in its foundations milestone: there is nothing to download yet.
> Follow progress on the [roadmap](https://github.com/addonium-app/addonium/milestones).

## Why

If you use addons from several sites, you probably run several managers. Addonium brings them
together in one app and adds the things players on macOS keep missing:

- **All your sources in one place:** CurseForge, Wago Addons, WoWInterface and GitHub Releases, in
  the order you prefer.
- **Adopts what you already have:** finds your WoW installs and existing addons, matches them to
  their sources and asks you to confirm before taking over.
- **Safe updates:** atomic installs, one-click rollback, and a backup of your `WTF` settings before
  every update batch.
- **Launcher:** launches each game version through Battle.net, shows patch status, and notices
  when the Blizzard Agent stops responding so you can restart it with one click.
- **News:** headlines from WoW news sources, filtered per game version, linking to the originals.
- **Moving computers:** each machine exports a snapshot to a folder you choose (Dropbox, iCloud,
  Syncthing, …) that another machine can import.

These are the v1 goals from the [product spec](docs/developers/spec.md), not finished features.

## Principles

- **Your keys, your calls.** You use your own API keys. They're stored only in the macOS Keychain,
  and every request goes straight from the app to the source. There is no Addonium server.
- **No telemetry.** The app sends nothing anywhere except the requests your actions need, plus
  an optional daily update check that you choose during setup. Updates install only when you say so.
- **Hands off the game.** Addonium never modifies game files and never sees your Battle.net
  login. It only writes inside `Interface/AddOns` and its own backups.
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
