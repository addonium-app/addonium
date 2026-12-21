# Addonium brand assets

The logo is an element tile: **An**, element **119**. Addonium is "the next element added to
the table" (the real periodic table ends at 118). Whether to explain the pun anywhere is left
open; for now it's an easter egg.

**Everything here is generated.** Don't edit the SVGs or PNGs by hand: change `BRAND` in
`scripts/brand/build.mjs` and run:

```sh
npm run brand
```

That rebuilds this folder, the macOS app icon set in `src-tauri/icons/` (via `tauri icon`), the
sidebar mark in `ui/src/lib/brand/`, the docs logo, header lockup and heading font in
`docs/assets/brand/`, and the `.dmg` window background in `src-tauri/dmg/background.tiff` (on
macOS, which combines the 1× and 2× pictures with `tiffutil`). Text is converted
to outlines, so no fonts need to be installed to render the files.

## Files

| File | Use |
|---|---|
| `mark.svg` | Full tile: number, symbol and element name. Large sizes (≥ 128 px), hero images |
| `mark-compact.svg` | Number and symbol, no name. Medium sizes (~48–96 px) |
| `mark-symbol.svg` | Symbol only. Small sizes (≤ 32 px): favicons, sidebar, toolbar |
| `lockup-light.svg` / `lockup-dark.svg` | Mark + "Addonium" wordmark for light / dark backgrounds (transparent) |
| `app-icon.svg` / `app-icon-1024.png` | macOS app icon on Apple's 1024 grid (824 px body), source for `tauri icon`. Symbol only: the number and name are unreadable at Dock sizes |
| `dmg-background.svg` / `.png` / `@2x.png` | The `.dmg` window's background (660×400 points): an arrow from the app to Applications. Icon positions must match `bundle.macOS.dmg` in `src-tauri/tauri.conf.json` (#165) |
| `fonts/` | Space Grotesk Bold and Medium (SIL Open Font License 1.1, `fonts/OFL.txt`) |

## Colours

| Name | Hex | Used for |
|---|---|---|
| Violet | `#5A48E0` | The tile; UI accent (light mode) |
| Violet light | `#8F82F5` | UI accent in dark mode |
| Amber | `#F5A524` | The atomic number; secondary accent |
| Ink | `#17162B` | Wordmark on light; dark backgrounds |
| Paper | `#F7F6FB` | Light backgrounds; wordmark on dark |

## Rules

- Keep the tile violet with white lettering. Don't recolour, rotate, outline or add effects.
- Leave clear space around the mark of at least a quarter of its width.
- Below 32 px use `mark-symbol.svg`; the number and name aren't legible that small.
- The wordmark is Space Grotesk Bold. Use the lockup files rather than setting the word yourself.
