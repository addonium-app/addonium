# CI and publishing

This page grows with M0. Lint/test CI (#3), the `main` ruleset's required checks (#4), and the
Codemagic macOS builds (#7) are added here as they land.

## Documentation site

The site you're reading is built with MkDocs (Material theme) from `/docs` and published to
**GitHub Pages at [docs.addonium.app](https://docs.addonium.app)**.

- **Workflow:** `.github/workflows/docs.yml` runs on every push to `main` that touches `docs/`,
  `mkdocs.yml` or the workflow itself, and on demand (`gh workflow run docs.yml`).
- **Build:** `mkdocs build --strict` with versions pinned in `docs/requirements.txt`. MkDocs stays on
  1.x because Material for MkDocs doesn't support MkDocs 2.
- **Deploy:** `actions/upload-pages-artifact` + `actions/deploy-pages`. The Pages source is
  "GitHub Actions", so there's no `gh-pages` branch.
- **Smoke test:** after each deploy the workflow fetches the home page, the developer guide and the
  TOC fields page from the live site, and fails if they don't serve the docs.
- **Domain:** `docs.addonium.app` is a `CNAME` to `addonium-app.github.io`. The domain is verified
  for the `addonium-app` org (which prevents takeover), and HTTPS is enforced.
- **Pull requests** don't deploy. CI builds the docs with `--strict` so broken links or nav entries
  fail before merge.

Preview locally with `pip install -r docs/requirements.txt && mkdocs serve`.

## Pinned actions

Third-party actions are pinned to full commit SHAs with the release tag in a comment, for example
`actions/checkout@<sha> # v7.0.1`. Dependabot (`github-actions` ecosystem) proposes updates weekly.
