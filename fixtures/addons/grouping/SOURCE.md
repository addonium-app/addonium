# Grouping fixtures

**Synthetic.** Fictional addon names and minimal TOCs, written for Addonium's tests. They
reproduce grouping patterns observed on a real install (2026-12-15):

- `BossMods-*`: a suite spread over **three source projects** (`X-Curse-Project-ID` 1001, 2002,
  3003). Some folders carry the ID, some only a dependency on the core, some an `X-Part-Of` hint.
  The `Party` folders form their own project.
- Regressions found on a real install:
  - `BossMods-Party-Gamma` and `-Delta`: two lone ID-less siblings must both join the
    established `Party` group, not block each other.
  - `BossMods-Arena-One` / `-Two`: `Two` names `One` via `X-Part-Of` and requires the core;
    `One` has no links of its own and joins only through `Two`. It must be labelled by how its
    set joined (dependency), not as sharing a source ID.
- `Voices*`: every folder names the root via `## Group`.
- `GearKit_*`: class modules that require the core (one lists it twice).
- `XpTool_*`: locale packs with no metadata link, only the name.
- `LibShared`, `Minimap`, `Minimap-Plus`, `MinimapExtras`: unrelated addons and a library that
  must stay separate. `Minimap-Plus` has its own project ID.
- `Kit-Bridge`: depends on two cores with the same stem, so it's ambiguous.
- `Broken`: no TOC named after the folder, so the game wouldn't load it.

Licence: Apache-2.0, like the rest of the repository.
