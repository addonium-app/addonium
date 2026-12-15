# For addon authors and integrators

This section explains how Addonium finds, matches and updates your addon, and which optional TOC
fields let you integrate more closely.

## How your addon gets matched

Addonium tries the following in order and stops at the first confident result:

1. **Project IDs in your TOC:** `X-Curse-Project-ID`, `X-Wago-ID`, `X-WoWI-ID`.
2. **Fingerprints:** file hashes compared against the source's release index (CurseForge fingerprint API).
3. **Name search:** a fallback the user has to confirm.

The single most useful thing you can do: **put your project IDs in every TOC you ship.** The BigWigs
packager does this for you if configured.

## Multi-folder addons

Addons that ship several folders (core plus modules) are grouped into one entry. Grouping uses the
source's release file list, so make sure every folder you ship comes from the same release zip.

## Distribution restrictions

If you have disabled third-party distribution on CurseForge, Addonium respects that. Users see a
message pointing them to your project page instead of a download.

## Optional integration features

- [TOC fields reference](toc-fields.md), including the planned **user-triggered data upload** action.
