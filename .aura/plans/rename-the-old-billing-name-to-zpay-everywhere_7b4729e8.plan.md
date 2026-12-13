---
name: Rename the old billing name to zpay everywhere
overview: 'Remove every trace of zpay''s former name from the repository: crates, packages, Rust identifiers, the zauth audience, the /health service name, docs, scripts, tests and .aura records, keeping CI green.'
created_at: 2026-12-13T02:22:34Z
author: 0d8af1572c3ef2570bd775f4f6a826ec92aab016f195d69370e03e19b8b9defe
model: claude/claude-opus-5-5
machine: aura-rus908-0d8a
todos:
- id: rename
  content: Rename crates, packages, identifiers, audience, health name, docs, scripts, .aura records
  status: pending
- id: verify
  content: Build, clippy, full tests incl. PostgreSQL
  status: pending
- id: ship
  content: Ship through merge queue, verify production deploy
  status: pending
---

# Rename the old billing name to zpay everywhere

Remove every trace of zpay's former name from the repository: crates, packages, Rust identifiers, the zauth audience, the /health service name, docs, scripts, tests and .aura records, keeping CI green.

## Todos

- [ ] Rename crates, packages, identifiers, audience, health name, docs, scripts, .aura records
- [ ] Build, clippy, full tests incl. PostgreSQL
- [ ] Ship through merge queue, verify production deploy

<!-- end of generated header: edit below -->

## What changes

- The five crates under `crates/` move to `crates/zpay-core`, `zpay-store`, `zpay-service`, `zpay-client`, `zpay-lago`; the root package becomes `zpay-vercel` (binary `billing` unchanged). `Cargo.toml`, `Cargo.lock`, `api/billing.rs`, `scripts/ci-check.sh` and the Python scripts follow.
- Rust identifiers follow (`zpay_core`, `zpay_store`, `ZpayClient`), the default log filter becomes `zpay=debug`, the Anthropic cost user agent becomes `AURA-zpay/1.0`.
- The zauth audience in `settings.rs` (and tests, docs) becomes `zpay` (decided by the user); `/health` reports `"service": "zpay"`.
- Docs and `.aura` records are rewritten; `docs/configuration.md` Decisions records the audience rename without spelling the old name.

## Constraints

- No database object carries the old name (checked `schema.sql` and store SQL), so nothing in the `zpay` schema changes.
- Workflows: the only hit is a `paths:` filter in `.github/workflows/vercel-inspect.yml` for a directory that no longer exists; it cannot break CI and is reported for the user to edit.

## Checks

`scripts/ci-check.sh build`, `cargo clippy --workspace --all-targets`, `scripts/ci-check.sh test postgres`, then ship and verify `/health` and the 401 on `/operator/api/session`.
