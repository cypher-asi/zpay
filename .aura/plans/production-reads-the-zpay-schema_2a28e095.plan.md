---
name: Production reads the zpay schema
overview: 'Every zpay Postgres connection opens with search_path set to the `zpay` schema (direct Neon host, since the pooler refuses that startup option), a startup check reports missing schema/tables/privileges in the log and in /health, the drop script is removed, and the docs say production uses the PR #82 schema.'
created_at: 2026-12-13T01:31:50Z
author: 29a58dfd5c2293816caf501b35d6bd7f91b50182bf1aa37948e6f0e1a31511d5
model: claude/claude-opus-5-5
machine: aura-rus905-29a5
todos:
- id: settings
  content: Add database_schema setting to Settings/ServiceConfig
  status: pending
- id: database
  content: Add z_billing_store::database (connect_options, neon_direct_host, check_schema) with unit tests
  status: pending
- id: wire
  content: Wire connect_options + startup check into api/billing.rs and main.rs; /health database field
  status: pending
- id: tests
  content: Postgres integration test for check_schema; bridge smoke loads fixture into schema zpay
  status: pending
- id: drop-script
  content: Remove scripts/prod-db
  status: pending
- id: docs
  content: Update configuration.md Decisions and other docs/comments
  status: pending
- id: verify
  content: Run tests/clippy, ship, confirm production /health and /v1/catalog/projects
  status: pending
---

# Production reads the zpay schema

Every zpay Postgres connection opens with search_path set to the `zpay` schema (direct Neon host, since the pooler refuses that startup option), a startup check reports missing schema/tables/privileges in the log and in /health, the drop script is removed, and the docs say production uses the PR #82 schema.

## Todos

- [ ] Add database_schema setting to Settings/ServiceConfig
- [ ] Add z_billing_store::database (connect_options, neon_direct_host, check_schema) with unit tests
- [ ] Wire connect_options + startup check into api/billing.rs and main.rs; /health database field
- [ ] Postgres integration test for check_schema; bridge smoke loads fixture into schema zpay
- [ ] Remove scripts/prod-db
- [ ] Update configuration.md Decisions and other docs/comments
- [ ] Run tests/clippy, ship, confirm production /health and /v1/catalog/projects

<!-- end of generated header: edit below -->

## Approach

PR #82 (commit 08f4694) already solved how to point zpay at the `zpay` schema: open every connection with `search_path=zpay` in the startup packet, and swap a Neon `-pooler` host for its direct host because Neon's PgBouncer refuses that startup option. PR #84 removed that module along with the migrations. This brings back only the connection part, without any migration code.

## Changes

- `crates/z-billing-service/src/settings.rs`: add the non-secret setting `database_schema: "zpay"` to `Settings` (PRODUCTION and LOCAL), with a test that it is a plain identifier. It goes into `ServiceConfig` as `database_schema`.
- `crates/z-billing-store/src/database.rs` (new): `connect_options(url, schema)` (pooler swap plus search_path, never quotes the URL), `neon_direct_host`, and `check_schema(conn, schema)`. The check reads the session's search_path, whether the schema exists, the role's USAGE on it, which of zpay's 19 tables are missing, and which tables the role can't read or write. Each problem has a plain message that says what to do, for example `GRANT USAGE ON SCHEMA zpay TO <role in DATABASE_URL>`.
- `api/billing.rs` and `crates/z-billing-service/src/main.rs`: connect with `connect_options`, run the check once at startup, log `error!` with the problem (or `info!` when it passes), and keep serving. Refusing to start would take /health down too.
- `/health` gets a `database` field: `"ok"`, or the problem as checked when this instance started. It's left out when nothing was checked (tests). `status` stays `"ok"`, so deploy checks keep their meaning. The result is stored in `AppState` (`with_database_check`).
- Tests: unit tests for the host swap and the options. A Postgres integration test in `crates/z-billing-store/tests/` loads the fixture into schema `zpay` of a throwaway database and checks that the check passes, then that a missing schema and a missing table are reported. `scripts/test-vercel-bridge.py` loads the fixture into schema `zpay`, the way 33ac957 did, and asserts that `/health` says `database: ok`.
- Remove `scripts/prod-db/` (the drop script, and the check script that only existed to decide on the drop).
- Docs: rewrite the Decisions in `docs/configuration.md` (production uses the PR #82 `zpay` schema; no migrations run on deploy; future schema changes are hand-run scripts) and turn "What fails without zpay tables" into "When zpay's tables are missing". Update the `DATABASE_URL` row, `docs/vercel-rust-preview.md`, `README.md`, `docs/operator-stripe-modes.md`, `docs/billing-catalog.md`, and the comments in `lib.rs`, `main.rs` and `api/billing.rs`. Add a changelog entry if `changelog.d/` exists.

## Verification

- `cargo test` for z-billing-store and z-billing-service, Postgres tests through the repo's throwaway-Postgres runner, the bridge smoke test, and clippy.
- Ship through the merge queue, then wait until `/health` shows the merge commit and `database: ok`, and `GET /v1/catalog/projects` (a public read, writes nothing) answers 200 with the seeded projects. It answers 500 today.

## Decisions

- The schema name is a settings constant, not an env variable, following the project's config rule.
- A failed check does not stop startup; it's reported in the log and in /health.
- The Neon pooler is bypassed through the direct host, which takes the same credentials, as PR #82 did. Each function instance keeps at most 4 connections.
