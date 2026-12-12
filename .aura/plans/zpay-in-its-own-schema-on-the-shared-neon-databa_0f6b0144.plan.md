---
name: zpay in its own schema on the shared Neon database
overview: Make zpay migrate and run in a dedicated `zpay` Postgres schema inside Neon's `neondb` (shared with zauth's `zid_kv` and Neon Auth), over a direct connection derived from the pooled DATABASE_URL, with a fact-based guard, then land it and verify the production deploy.
created_at: 2026-12-12T20:49:47Z
author: e410f1d08d91a41f497e956cdd013847072c4592433f93c0297e4f52e1b659f7
model: claude/claude-opus-5-5
machine: aura-rus896-e410
todos:
- id: db-module
  content: Add z_billing_store::database (SCHEMA, Neon direct host, connect_options) with unit tests
  status: pending
- id: upgrade-in
  content: Add migrate::upgrade_in with schema creation and the other-schema ledger guard
  status: pending
- id: binary
  content: 'zpay-migrate: connect via database::connect_options, check session search_path, upgrade_in, print target on success'
  status: pending
- id: runtime
  content: api/billing.rs and service main.rs connect with connect_options and migrate into zpay
  status: pending
- id: tests
  content: 'Postgres tests: zid-like public ledger untouched, zpay records elsewhere refused, binary end to end; run against docker Postgres'
  status: pending
- id: docs
  content: Update configuration.md Decisions and production-migrations.md, changelog if any
  status: pending
- id: ship
  content: Ship through the merge queue and verify the production run, /health and session endpoint
  status: pending
---

# zpay in its own schema on the shared Neon database

Make zpay migrate and run in a dedicated `zpay` Postgres schema inside Neon's `neondb` (shared with zauth's `zid_kv` and Neon Auth), over a direct connection derived from the pooled DATABASE_URL, with a fact-based guard, then land it and verify the production deploy.

## Todos

- [ ] Add z_billing_store::database (SCHEMA, Neon direct host, connect_options) with unit tests
- [ ] Add migrate::upgrade_in with schema creation and the other-schema ledger guard
- [ ] zpay-migrate: connect via database::connect_options, check session search_path, upgrade_in, print target on success
- [ ] api/billing.rs and service main.rs connect with connect_options and migrate into zpay
- [ ] Postgres tests: zid-like public ledger untouched, zpay records elsewhere refused, binary end to end; run against docker Postgres
- [ ] Update configuration.md Decisions and production-migrations.md, changelog if any
- [ ] Ship through the merge queue and verify the production run, /health and session endpoint

<!-- end of generated header: edit below -->

## Findings
- The deploy's `DATABASE_URL` is the GitHub environment secret on `zpay-vercel-production-env` (`secrets.DATABASE_URL` in the `deploy-production` job). Nothing pulls Vercel env at deploy time; the function reads Vercel's own `DATABASE_URL` at runtime. The secret holds the pooled URL (`-pooler` host, database `neondb`).
- The `zid_kv` table and its `_sqlx_migrations` row come from zauth (`cypher-asi/zauth`, `crates/zid-storage/migrations/0001_create_zid_kv.sql`, run by zid-server's sqlx migrator on connect). zpay does not depend on zauth's crates. The database also has a `neon_auth` schema (9 tables).
- Earlier sessions read `DATABASE_URL_UNPOOLED` from a `vercel env pull` file, so the Vercel project has the unpooled URL; GitHub's copy cannot be listed (403). Neon's direct host is the pooled host with `-pooler` removed from the endpoint label, so the direct connection can be derived without any new secret.
- Neon's pooler rejects a `search_path` startup option, so a schema per app needs direct connections, also at runtime.

## Design
- New module `z_billing_store::database`: `SCHEMA = "zpay"`, `connect_options(url)` parses the URL, swaps a Neon `-pooler` host for its direct host and sets `search_path=zpay` as a startup option. Used by `zpay-migrate`, the Vercel function and the service binary.
- `migrate::upgrade_in(conn, schema, dry_run)`: inside the one transaction and after the advisory lock, `CREATE SCHEMA IF NOT EXISTS`, then works in that schema with its own `_sqlx_migrations`. `upgrade` (current schema) stays for tests.
- Guard, on facts: refuse if the session's `search_path` is not `zpay` (the startup option was dropped, so runtime would not see zpay's tables); refuse if another schema's `_sqlx_migrations` holds a zpay migration checksum (zpay's data lives elsewhere); the existing checksum refusal inside the zpay schema remains. Nothing outside the `zpay` schema is written.
- The binary prints the database, shortened host (direct or derived), user and schema on success too.

## Docs
- `docs/configuration.md` Decisions and the `DATABASE_URL` row; `docs/production-migrations.md` replaces the PR #81 advice (no secret swap needed).
