# TOC fixtures

**All files here are synthetic.** They were written for Addonium's tests and contain no content from
real addons. They reproduce the *patterns* seen in a survey of 252 real TOC files (2026-12-15):
CRLF line endings (70%), an occasional UTF-8 BOM, comma-separated `## Interface` lists (50%),
WoW colour and texture escape codes in titles, localised `Title-xxXX` / `Notes-xxXX` fields,
dependency lists with stray spaces and trailing commas, source IDs (`X-Curse-Project-ID`,
`X-Wago-ID`, `X-WoWI-ID`), and the grouping/loading hints `X-Part-Of`, `Group` and
`AllowLoadGameType`.

`line-conditions.toc` follows a pattern seen later (2026-12-21): header lines ending in
`[AllowLoadGameType …]` / `[ExcludeLoadGameType …]`, with a field repeated once per game version
(#245).

Two encodings weren't seen in that survey but are handled defensively: Windows-1252
(`windows-1252.toc`) and UTF-16 with a BOM (`utf16le.toc`).

Licence: Apache-2.0, like the rest of the repository.
