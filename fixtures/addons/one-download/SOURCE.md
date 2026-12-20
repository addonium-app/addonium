# One download, three folders

**Synthetic.** Fictional names and minimal TOCs, written for Addonium's tests (#159). Shaped
like Questie on a real install (2026-12-20): one download ships `QuestLog`, `QuestLogDB` and
`QuestLogTrace`. Only the root declares project IDs, and it names the others in
`## OptionalDeps` alone. The scan can't safely group them, so they stay three addons until an
exact release match shows they ship together.

Licence: Apache-2.0, like the rest of the repository.
