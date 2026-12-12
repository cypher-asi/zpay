# Production database migrations

zpay's production database is the Neon store `zpay_production_db` that Vercel's
Neon integration attached to the zpay Vercel project. The Postgres database
inside it is Neon's default, `neondb`, and it is shared: zauth's zid keeps its
`zid_kv` table and its own `_sqlx_migrations` in `public`, and Neon Auth keeps
the `neon_auth` schema. zpay keeps all of its tables and its own
`_sqlx_migrations` in the schema **`zpay`** and never writes outside it
(see [zpay's schema in a shared database](#zpays-schema-in-a-shared-database)).
PostgreSQL is zpay's only store. This page covers how that database gets
migrated, how to add a migration, and how to see which migrations it has.

## How production is migrated

Every release migrates production before it deploys. The `deploy-production`
job in `.github/workflows/ci.yml` runs these steps in order:

1. **Check release settings.** If the environment secret `DATABASE_URL` is
   missing, the job stops with an error that names it. Nothing is deployed.
2. **Verify the upgrade tool.** `zpay-migrate` is the binary the `ci` job built
   from the same commit and tested in the same run. The deploy job downloads it
   and checks its SHA-256.
3. **Migrate production database.** It runs `zpay-migrate apply` against
   `DATABASE_URL`, in schema `zpay`, over a direct connection. If that fails,
   the database is left unchanged, the run goes red and nothing is deployed.
4. **Deploy** with `vercel deploy --prebuilt --prod`, then the existing checks.

Neither the Vercel function nor `/health` runs migrations. `/health` stays
static and never touches the database.

### Why at deploy time and not at service start

Migrating at deploy time is the usual choice for serverless apps, and it is
safer here:

- The schema is ready before the new code takes traffic. If the function
  migrated on startup, the new deployment would already serve
  `zpay.zero.tech` while its schema was still missing. A failed migration
  would then mean a broken production, not a red run.
- Only one release runs at a time (`concurrency: vercel-production`), so only
  one migration runs at a time. Cold starts are many and run in parallel, and
  DDL does not belong on the request path.
- A failure is visible in Actions, next to the commit that caused it.

The cost is one secret in the GitHub environment (below). The long-running
service binary (`z-billing-service`, used outside Vercel) still migrates on
startup, using the same code.

### What `zpay-migrate apply` does

The code is `crates/z-billing-store/src/migrate.rs` (with `migrate/plan.rs`
and `migrate/catalog.rs`). The binary is
`crates/z-billing-store/src/bin/zpay-migrate.rs`; how it connects is
`crates/z-billing-store/src/database.rs`.

- **Schema `zpay`, direct connection.** The tool opens its connection with
  `search_path=zpay` as a startup option. A Neon pooled host
  (`ep-…-pooler.<region>.aws.neon.tech`) is replaced by its direct host (the
  same name without `-pooler`, which is the host of Neon's
  `DATABASE_URL_UNPOOLED`; same user and password), because Neon's pooler
  refuses that startup option and DDL belongs on a direct connection anyway.
  It then checks that the session's `search_path` really is `zpay`, and
  upgrades with `migrate::upgrade_in`, which creates the schema if it is
  missing (inside the same transaction) and keeps its records in
  `zpay._sqlx_migrations`.
- **The guard against the wrong database.** It refuses, changing nothing,
  when: the session does not resolve names in `zpay` (the server dropped the
  startup option, so the function would not see zpay's tables); another
  schema's `_sqlx_migrations` already records one of zpay's migrations with
  its checksum (zpay's data is there, so an empty second copy is not
  started); or `zpay._sqlx_migrations` holds a record whose checksum is not
  zpay's file and whose schema cannot confirm it (another application's
  ledger in zpay's schema). Other applications' schemas, tables and ledgers
  are fine and are never written. A successful run prints, first, the
  database, shortened host (and whether a pooler was swapped for its direct
  host), shortened user and schema it reached.

- **One transaction, one lock.** The whole run is a single transaction. It
  holds the same advisory lock as `sqlx migrate run`, so two runs never
  overlap. The database either ends up fully upgraded or exactly as it was.
  `lock_timeout` is 15 s, so the run never keeps production queries waiting
  behind a table lock for longer than that. If it times out, it fails and the
  next release tries again.
- **It works from any starting state.** Before changing anything, it builds a
  reference schema. Inside a savepoint, it runs every migration in a scratch
  schema (`zpay_migrate_reference_<pid>`) and reads the catalog after each
  one: tables, columns, constraints, indexes, triggers and functions. Then it
  rolls the savepoint back, so none of that is kept. Next it compares the
  reference with the live schema and with `_sqlx_migrations`, one migration
  at a time:

  | State of the migration | What happens |
  |---|---|
  | Recorded, schema present | Nothing. |
  | Schema present, no record (applied by hand) | **Adopted**: the record is written and the SQL does not run. |
  | Recorded under an older checksum, current schema present | **Re-recorded**: the checksum is updated. |
  | Absent | **Applied**: the SQL runs and the record is written. This happens once, because the record is written in the same transaction. |
  | Partly present, only columns or indexes missing on existing tables, and the file has no data statements | **Repaired**: the missing columns or indexes are added, then the migration is recorded. This covers `0003`, which gained two columns after it was first written. |
  | Partly present in any other way | **Refused**: the run fails, lists what is present and what is missing, and changes nothing. |
  | Recorded, but none of its schema is present | **Refused**. |
  | A record with `success = false` | **Refused**. |

  At the end the live schema must contain the whole reference schema, or the
  run fails. Extra tables or columns in production are fine.
- **It never removes data.** The tool drops nothing and rewrites no rows.
  Existing rows change only through a migration's own SQL, and migrations are
  additive (see below). Adopting and re-recording write only to
  `_sqlx_migrations`.
- **It stays compatible with sqlx.** It keeps records in sqlx's table with
  sqlx's checksums (`execution_time = -1` marks a record written without
  running the SQL). Afterwards, `sqlx migrate run` and `sqlx::migrate!().run()`
  accept the database as is.
- **It never prints the URL.** Under GitHub Actions it first masks the URL's
  host, user and password, in case a server error quotes one of them.
  Connection errors never include the URL.
- **A failed run says which database it reached.** See
  [When the upgrade refuses or fails](#when-the-upgrade-refuses-or-fails).

Other modes: `zpay-migrate apply --dry-run` does the same work and rolls it
back. `zpay-migrate status` only reads `_sqlx_migrations`, in a read-only
transaction.

## The one setting only the user can provide

| Where | Kind | Name | Value |
|---|---|---|---|
| GitHub → Settings → Environments → `zpay-vercel-production-env` | Secret | `DATABASE_URL` | The `DATABASE_URL` Vercel's Neon integration set on the zpay project (Neon store `zpay_production_db`, Postgres database `neondb`). Pooled or unpooled both work: a `-pooler` host is swapped for its direct host. |

The secret has to be copied by hand because Vercel stores its `DATABASE_URL` as
Sensitive, so neither the API nor `vercel env pull` returns it. The deploy job
reads only this GitHub secret; it pulls nothing from Vercel. The environment
only allows `main`, so pull request runs never see the secret. If the
database's password is rotated, update this secret along with the Vercel
variable. Otherwise the next release fails at the migrate step and nothing is
deployed.

The secret set since run 49022168857 (host `ep-…bmt7-pooler.c-12.us-east-1.aws.neon.tech`,
database `neondb`, user `neo…wner`) is the right one. Earlier advice on this
page (PR #81) to replace it with a direct URL naming a database
`zpay_production_db` was wrong: no such Postgres database exists, the store
is called that, and the pooled host needs no change.

The Vercel function reads Vercel's own `DATABASE_URL` at runtime and connects
the same way (direct host, schema `zpay`), so while the two copies of
`DATABASE_URL` name the same database, the function reads exactly the schema
the release migrated.

## Seeing which migrations production has

- **Deploy log.** The "Migrate production database" step prints where it
  connected, one line per migration and a summary, for example
  `reached database neondb on host ep-…bmt7.c-12.us-east-1.aws.neon.tech, port 5432 (direct; DATABASE_URL names the Neon pooler ep-…bmt7-pooler.c-12.us-east-1.aws.neon.tech, so its direct endpoint was used), user neo…wner, schema zpay`,
  then one line per migration, then
  `schema zpay: 16 of 16 migrations recorded, latest 0018 billing catalog; this run applied 16, adopted 0, re-recorded 0, repaired 0`.
  The same lines are in the run summary under "Production database
  migrations". Every release prints them, including one that changes nothing.
- **By hand**, with the URL in your environment and never in a file:
  `DATABASE_URL=... cargo run -p z-billing-store --bin zpay-migrate -- status`
  (reads `zpay._sqlx_migrations`).

## When the upgrade refuses or fails

A failed run prints, on stderr (in the step log and in the run summary),
first the error and then what it can read about the database. A refusal
prints both blocks below; any other failure after the connection prints the
second one only.

### What the schema held (refusals)

A refusal names the migration and the reason, then prints what the schema
held, read in the same transaction (`migrate/diagnosis.rs`):

- every row of `_sqlx_migrations`: version, recorded description, date,
  whether its SQL ran, and which file of this build its checksum equals (the
  same version, another version, or none).
- which of the tables this build's migrations create are present, and which
  are missing.
- how many other tables the schema has.

### Which database the run reached (every failure)

After the error, `zpay-migrate` reads facts about the database it reached in
a separate `READ ONLY` transaction with a 10 s statement timeout, then rolls
it back (`migrate/inspect.rs`). They tell a `DATABASE_URL` that names the
wrong database apart from a database that holds another app's migrations. A
refusal now prints these lines (placeholders in angle brackets):

```text
zpay-migrate: migration 0001 (create accounts): recorded with a checksum that is not this build's file (an earlier version of it, or a migration of another application), and its schema cannot confirm this version ran
what schema <public> holds (read in the same transaction):
  _sqlx_migrations: <K> records, <F> of them match no migration file of this build
    0001 "<description>", recorded <date>, its SQL ran; checksum matches no file of this build (this build's 0001 is "create accounts")
  tables this build's migrations create: <P> of 19 present; missing: accounts, <table>, ...
  other tables in schema <public>: <T> (not named here)
nothing was changed (the upgrade runs in one transaction)
database this run reached (read-only diagnostics; the password and URL are never printed):
  host <ep-...abcd>.<region>.aws.neon.tech, port <5432> (from DATABASE_URL, a Neon pooler swapped for its direct host; shortened)
  database <database>, user <use...ner>, server version <16.x>
  current schema <public>, search_path <"$user", public>
  schemas: <public> (<N> tables)
  tables in <public> (<N>): <table>, <table>, ..., and <M> more
  _sqlx_migrations in <public>: <K> rows
    0001 <description>, success <true>, checksum <12 hex>; this build expects 0001 create accounts, checksum <12 hex> (<matches|differs>)
    <version> <description>, success <true>, checksum <12 hex>; unknown to this build
  this build's migrations with no row (<U>): 0002, 0003, ...
```

- **What it reads.** `current_database()`, `current_user`, `server_version`,
  `current_schema()`, `search_path`, the non-system schemas and their table
  counts, the tables of the current schema (the first 40 are named, the rest
  counted), and every `_sqlx_migrations` row (up to 500). Each row shows the
  first 12 hex digits of its checksum, next to the checksum this build
  expects for that version.
- **What stays hidden.** The password and the URL are never read into the
  output. The host and user are shortened, for example
  `ep-…c3d4.eu-central-1.aws.neon.tech` and `zpa…wner`, because the job masks
  them in full and a full value would show only as `***`. The shortened form
  is still enough to compare with the Neon console. Text from the database is
  printed with control characters escaped, so it cannot start a log line of
  its own. Table names are printed: they are what tells whose database it is,
  and the logs are public, so nothing secret should be in a table name.
- **Reading them.** Production is database `neondb` on endpoint
  `ep-…bmt7` (`c-12.us-east-1`), user `neo…wner`, schema `zpay`. Another
  database name or endpoint means the secret names another database. If they
  match but the tables and `_sqlx_migrations` descriptions in schema `zpay`
  belong to another app, that schema holds something else.
- **What they do not change.** The exit status and the outcome of the run
  are the same with or without them. If they cannot be read, one line says
  so. A run that succeeds prints nothing new. If the tool cannot connect at
  all, it prints only what the URL names, under
  `database DATABASE_URL names (not reached; ...)`: shortened host, port,
  database name and shortened user.

### The first production release (run 48925194119, 2026-12-12)

History. The fixes this section and the next one proposed (point the secret
at another database) are superseded by
[zpay's schema in a shared database](#zpays-schema-in-a-shared-database).

The first release with `DATABASE_URL` set stopped at "Migrate production
database" with:

```text
migration 0001 (create accounts): recorded with another checksum (an earlier
version of the file), and its schema cannot confirm the current version
nothing was changed (the upgrade runs in one transaction)
```

What that means: `zpay_production_db` already has a `_sqlx_migrations` table
with a successful record for version 1, its checksum is not the checksum of
`0001_create_accounts.sql`, and none of what 0001 creates (`accounts`,
`credit_transactions`, `usage_events`, their columns and index) is in the
connection's schema. `0001_create_accounts.sql` has never changed since it was
committed (`acd5b22`), so "an earlier version of the file" cannot be the
explanation. The record was written by something else: most likely another
application's sqlx migrations in the same database, or a schema other than
the one zpay's tables are in.

**Decision: the guard stays as it is.** Re-recording version 1, or applying
zpay's migrations next to a ledger that describes another schema, would mix
two migration histories in one table and could leave zpay's later
migrations "recorded" without having run. The upgrade refuses instead and
changes nothing, which is what happened. This change only adds the
diagnosis above to the refusal, so the next release log shows what the
database holds. The tool's decisions are unchanged and every existing test
still holds; `a_ledger_from_another_application_is_refused_and_described`
covers this state.

The one-time fix depends on what the diagnosis shows, and is the user's to
make, because only the user can see the database:

- **Another application's tables and records** (zpay's tables missing, other
  tables counted, records that match no file): `DATABASE_URL` points at the
  wrong database, or zpay must share it. Point the secret at an empty
  database (or schema) for zpay, such as a new Neon database
  `zpay_production_db` on the same branch, then re-run the release. The
  upgrade creates everything there. Do not delete the other records.
- **zpay's tables present in another schema**: set the role's `search_path`
  (or `?options=-csearch_path%3D<schema>` in the URL) to that schema.
- **A ledger left by an abandoned zpay attempt, with no zpay data**: only
  then may the user drop `_sqlx_migrations` by hand after checking it holds
  nothing else; the next release adopts or applies everything.

### What the diagnosis showed (run 48931120079, 2026-12-12)

The release after the diagnosis landed printed:

```text
_sqlx_migrations: 1 records, 1 of them match no migration file of this build
  0001 "create zid kv", recorded 2026-12-09 02:08Z, its SQL ran; checksum matches no file of this build
tables this build's migrations create: 0 of 19 present
other tables in schema public: 1 (not named here)
```

So the database `DATABASE_URL` names holds another application's data: one
migration, "create zid kv", applied on 2026-12-09, and its one table. No zpay
table and no zpay record are there. It is the first case above.

That decision ("zpay does not share that database", with a secret swap as the
user's action) was replaced the same day; see the next section.

## zpay's schema in a shared database

**What production is (run 49022168857, `149f05b`).** The user confirmed that
the `DATABASE_URL` the release uses is zpay's production database: Vercel's
Neon integration created it for the zpay project. The Vercel store is named
`zpay_production_db`, but the Postgres database inside it is Neon's default
`neondb`. It holds:

- `public.zid_kv` and `public._sqlx_migrations` with one row, version 1
  "create zid kv". Both come from zauth
  (`cypher-asi/zauth`, `crates/zid-storage/migrations/0001_create_zid_kv.sql`),
  whose zid-server runs sqlx's migrator on connect against its own
  `DATABASE_URL_UNPOOLED`/`DATABASE_URL`. zpay's code and dependencies never
  wrote them; zauth was pointed at this Neon store too (recorded
  2026-12-09 02:08Z). zauth may be using it in production, so its rows are
  live identity data.
- the `neon_auth` schema (9 tables) of Neon Auth.
- no zpay table.

**Decision: zpay gets its own schema, `zpay`, with its own
`_sqlx_migrations` in it** (decided by COO9). Both migration histories keep
version 1 without colliding, each migrator only reads its own ledger, zpay
never writes in `public` or `neon_auth`, and zauth's future tables cannot
clash with zpay's names. A separate Neon database would also work but needs
the user to create it and change both URLs; a separate migrations table name
in `public` is not supported by sqlx 0.8 and would still mix table names.

**How every zpay connection gets there.** `database::connect_options` sets
`search_path=zpay` in the startup packet and swaps a Neon `-pooler` host for
its direct host. The release's `zpay-migrate`, the Vercel function
(`api/billing.rs`) and the long-running service all use it. Neon's pooler
refuses a `search_path` startup option, and a session-level `SET` behind a
transaction-mode pooler could leak onto connections zauth shares, so zpay uses
the direct endpoint. The function opens at most 4 connections per instance.
If production traffic ever approaches the compute's direct connection limit,
raise the compute size or schema-qualify zpay's queries and go back to the
pooler.

**The guard, on facts.** The old reading ("the database must be named
`zpay_production_db` and the host must not be a pooler") is gone. What the
release checks instead is listed under
[What `zpay-migrate apply` does](#what-zpay-migrate-apply-does): the session
really works in `zpay`, no other schema already records zpay's migrations,
and `zpay._sqlx_migrations` holds only zpay's records. A successful release
prints the database, host, user and schema it reached.

**Nothing for the user to do.** The secret and Vercel's variable stay as they
are. The first release after this change creates schema `zpay`, applies all
16 migrations (through 0018) in it, records them in `zpay._sqlx_migrations`
and deploys. `public` and `neon_auth` are untouched.

## Adding a migration

1. Add `crates/z-billing-store/migrations/NNNN_short_name.sql`, numbered after
   the newest file. Never edit, rename or renumber a file that is on `main`:
   production has it recorded by checksum.
2. Keep it **additive**: new tables, new nullable columns or columns with a
   default, new indexes, seeds with `ON CONFLICT DO NOTHING`. During a release
   the previous deployment keeps serving for a moment against the new schema,
   and if a deploy fails after migrating, the old code stays live on it. So
   never drop or rename a column or table that `main` still reads. Do that
   in a later migration, once no deployed code uses it.
3. A migration that only changes data (no schema change) must be safe to run
   again. Its record is the only proof it ran.
4. Do not mark a migration `-- no-transaction`. The upgrade runs in one
   transaction and refuses such files.
5. Run the PostgreSQL tests against a disposable server:
   `DATABASE_URL=postgres://postgres:postgres@127.0.0.1:55432/postgres scripts/test-postgres.py`.
   `crates/z-billing-store/tests/migrate.rs` upgrades databases in every
   starting state with the new file included.
6. Merge. The next release applies the migration before it deploys the code
   that needs it. Nobody runs anything by hand.

## Tests

`crates/z-billing-store/tests/migrate.rs` runs against fresh databases on a
disposable server (`#[ignore = "requires disposable PostgreSQL ..."]`, run by
`scripts/test-postgres.py` in the `postgres-tests` job). Its cases:

- an empty database
- one migrated by sqlx through 0016
- tables created by hand with no record at all
- records for only the first migrations
- the original `0003` recorded under its old checksum
- a migration half applied by hand (refused, nothing changes)
- a recorded migration whose tables are gone (refused)
- a failed record (refused)
- a ledger written by another application (refused, with the diagnosis)
- a dry run
- a new migration arriving
- an unknown record from a newer release
- two upgrades at once
- `status`
- another app's database inspected after the refusal: the read-only facts
  name its database, tables and records next to this build's checksums, and
  change nothing
- production's shape: another app's ledger and table in `public` and a
  `neon_auth` schema. `upgrade_in` applies everything in schema `zpay` and
  leaves the rest byte for byte the same; both migrators still accept their
  own ledgers
- zpay's records already in another schema (refused, schema `zpay` not
  created)
- a session whose `search_path` is not `zpay` (caught)
- the `zpay-migrate` binary on another app's ledger inside schema `zpay`: it
  exits 1, prints the diagnostics and never prints the URL or password; on
  production's shape it succeeds, names the database and schema it reached
  and prints no diagnostics

The tests also check that billing rows stay byte for byte the same and that
sqlx's own migrator accepts the result. The planner's unit tests are in
`migrate/plan.rs`. `tests/vercel_config.rs` checks that `deploy-production`
migrates before it deploys.
