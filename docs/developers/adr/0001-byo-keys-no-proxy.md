# ADR-0001: Bring-your-own API keys, no proxy

- **Status:** Accepted
- **Date:** 2026-12-15

## Context
CurseForge's 3rd Party API terms make keys non-transferable, forbid caching API data, and include a
clause against building products that compete with CurseForge. Shipping our key inside the binary
would breach the terms. A proxy holding our key would centralise quota, cost and legal exposure.
CurseForge for Studios now issues API keys instantly through self-service. Wago Addons also uses
per-user keys.

## Decision
Every user supplies their own keys for sources that need them. All API calls go directly from the
client to the source. We run no server.

## Consequences
- Each user is the API "developer" under the source's terms; we hold no key.
- Quota is per user; throttling and backoff live in the client.
- Onboarding needs clear key-creation instructions per source.
- If CurseForge self-service closes, CurseForge degrades to "advanced users only" while the other sources keep working.

## Alternatives considered
- **Embedded key:** violates non-transferability.
- **Throttling/caching proxy:** caching is prohibited, quota and cost are centralised, and it's an extra service to run.
