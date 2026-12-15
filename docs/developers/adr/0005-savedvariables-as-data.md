# ADR-0005: SavedVariables parsed as data only

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
SavedVariables files are Lua source written by the game client. The planned upload action and any
inspection features need their contents. Executing them would turn a file from any addon into code
running inside our app.

## Decision
Parse SavedVariables with a strict parser that accepts only Lua table literals (strings, numbers,
booleans, nil, nested tables). Anything else is a parse error. Never embed or call a Lua interpreter.

## Consequences
- Our own parser crate (`svparse`) with fuzzing and real-world fixtures.
- Exotic constructs fail safely instead of executing.

## Alternatives considered
- **mlua / sandboxed interpreter:** large attack surface, and sandbox escapes are a known class of bug.
