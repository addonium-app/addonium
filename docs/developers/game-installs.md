# WoW install layout

How Addonium finds World of Warcraft and the game versions inside an install. Code:
`crates/launcher` (`discover`, `.build.info` and `.flavor.info` parsers, product codes).
Discovery only reads; nothing is ever written inside the game folder (hard rule 2).

!!! warning "Undocumented, observed behaviour"
    Blizzard doesn't document any of this. Everything below was observed on real installs
    (macOS, December 2026) and may change. Code that depends on it is isolated in
    `addonium-launcher` so it can be fixed in one place.

## Where installs live

`InstallLocator` lists candidate folders per platform (ADR-0006). macOS checks
`/Applications/World of Warcraft`. Users can add other install roots; they're stored in the
settings (see [Architecture](architecture.md#onboarding)). Two installs with the same game version
folder can't both be managed yet: later duplicates are set aside as ignored (#220, long-term fix
#224).

## The install folder

```
World of Warcraft/
  .build.info              Battle.net's list of products in this install
  _classic_era_/           one folder per game version, named _<something>_
    .flavor.info           product code of this folder
    World of Warcraft Classic.app
    Interface/AddOns/      addons, one folder each
    WTF/                   settings and SavedVariables
  _forever_/
  _retail_/
  Data/                    shared game data
```

### `.build.info`

A header of `Name!TYPE:size` columns separated by `|`, then one row per product. Addonium reads
the `Product`, `Version` (for example `1.15.9.71313`), `Active` and `Branch` columns. A row's
column count must match the header, or the file is rejected (strict parser, never panics).

**Only products Battle.net currently manages appear here.** A game-version folder can exist
without a row.

### `.flavor.info`

Inside each game-version folder: a `Product Flavor!STRING:0` header, then the product code. Not
every folder has one; an observed leftover `_retail_` folder didn't. In that case the product is
inferred from the folder name and marked as inferred.

### Game version number

From the `.build.info` row for the product, including the build (`1.15.9.71313`). If Battle.net
doesn't list the product (for example an inactive beta), it comes from the app bundle's
`CFBundleShortVersionString` (`1.60.1`). The version decides which TOC files apply (see the
integrator page on TOC fields). Observed: the "Classic Beta" product was a 1.60 (Forever) client.

## Game-version states

| State | Meaning | How it's detected |
|---|---|---|
| **Installed** | Battle.net lists it and the game is there | Active `.build.info` row for the product **and** a `*.app` in the folder |
| **Inactive** | The game files are there, but Battle.net doesn't list it as active | A `*.app` or a `.flavor.info`, but no active row |
| **Leftover** | Only remnants such as `Interface/AddOns` remain | Neither of the above |

Folder names are never trusted for the version: `.flavor.info` comes first, then the folder name as
a labelled guess.

## Launcher icons

The Launcher shows each game version's **own app icon**, read from the installed bundle. We never
ship Blizzard artwork. `app_icon_png` reads `CFBundleIconFile` from `Contents/Info.plist`, opens
that `.icns` under `Contents/Resources` (names containing `/` or `..` are refused) and renders the
variant closest to the requested size as PNG. The UI receives it as a `data:` URL, which the CSP
allows. Observed: Classic Era and Forever both use `wow.icns`; the Classic Beta uses
`wow-test.icns`.

The Launcher hides **leftover** game versions and greys out **inactive** ones. The order is the
user's (`launcher.order` setting, a list of folder names); versions not in that list follow in
discovery order. `launcher_games` in `addonium-core` implements this and is unit-tested.

## Product codes

| Code | Label | Folder | Verified |
|---|---|---|---|
| `wow` | Retail | `_retail_` | no |
| `wow_classic` | Classic | `_classic_` | no |
| `wow_classic_era` | Classic Era | `_classic_era_` | **observed** |
| `wow_anniversary` | Anniversary | `_anniversary_` | no |
| `wowf` | Forever | `_forever_` | **observed** |
| `wowt` | Retail PTR | `_ptr_` | no |
| `wowxptr` | Retail Experimental PTR | `_xptr_` | no |
| `wow_beta` | Retail Beta | `_beta_` | no |
| `wow_classic_ptr` | Classic PTR | `_classic_ptr_` | no |
| `wow_classic_beta` | Classic Beta | `_classic_beta_` | **observed** |
| `wow_classic_era_ptr` | Classic Era PTR | `_classic_era_ptr_` | no |

Unknown codes are kept as-is and labelled from the folder name (`_camelot_` → "Camelot"), never
guessed. When you see a new code on a real install, add it here and in `products.rs`, marked
*observed*.

## Testing against a real install

Unit tests build synthetic installs in temp folders. To check a real one (read-only):

```sh
ADDONIUM_WOW_ROOT="/Applications/World of Warcraft" \
  cargo test -p addonium-launcher -- --ignored --nocapture
```
