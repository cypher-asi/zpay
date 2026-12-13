<h1 align="center">zpay</h1>

<p align="center">
  <b>Credit-based billing system for the AURA platform.</b>
</p>

## Overview

zpay is the billing service for AURA. It handles credit accounts, usage-based billing, and payment processing. Users purchase Z Credits which are spent on LLM inference, compute resources, and API calls. aura-gateway calls zpay to check balances and debit credits on every LLM request.

Repository: [cypher-asi/zpay](https://github.com/cypher-asi/zpay)

Intended public domain: `zpay.zero.tech`

The Rust crates, JWT audience, and health response retain their `z-billing` identifiers for compatibility.

---

## Quick Start

### Prerequisites

- Rust 1.75+
- PostgreSQL 15+

### Setup

```
export DATABASE_URL=postgres://...   # plus any other secrets you need, below
cargo run -p z-billing-service --features local-dev
```

The server starts on `http://127.0.0.1:8080` with the developer settings
(`settings::LOCAL`). Without `--features local-dev` it runs production's
settings and listens on `0.0.0.0:8080`.

### Health Check

```
curl http://localhost:8080/health
```

### Configuration

Non-secret settings (zero sign in URLs, Stripe plans, return URL, CORS,
limits) are constants in
[`crates/z-billing-service/src/settings.rs`](crates/z-billing-service/src/settings.rs),
not environment variables. See [docs/configuration.md](docs/configuration.md)
for the production values and how to change them.

Environment variables are secrets, plus one exception the user chose: the
operator list `OPERATOR_IDENTITY_IDS`.

| Variable | Required | Description |
|---|---|---|
| `DATABASE_URL` | Yes | PostgreSQL connection string; the service refuses to start without it |
| `OPERATOR_IDENTITY_IDS` | For the operator console | Comma-separated zero sign in identity UUIDs allowed to use the operator console. Unset or empty: nobody. Any entry that is not a UUID: nobody, logged as an error. Not a secret; see [docs/configuration.md](docs/configuration.md#operator-identities-operator_identity_ids) and [docs/operator-identity.md](docs/operator-identity.md) |
| `STRIPE_API_KEY` | For payments | Stripe secret key |
| `STRIPE_WEBHOOK_SECRET` | For payments | Stripe webhook signing secret |
| `STRIPE_TEST_API_KEY`, `STRIPE_TEST_WEBHOOK_SECRET` | No | Separate Stripe test account for the operator console |
| `PAYMENTS_INTERNAL_TOKEN` | No | Payments internal API credential (falls back to `INTERNAL_SERVICE_TOKEN`) |
| `ZOS_API_INTERNAL_TOKEN` | No | zOS Pro status sync (falls back to `INTERNAL_SERVICE_TOKEN`) |
| `ADMIN_API_KEY` | No | Admin key for manual credit operations |
| `AUTH_COOKIE_SECRET` | No | Shared secret for HS256 token validation (same as aura-network); not accepted for operator sessions |
| `MIXPANEL_PROJECT_TOKEN` | No | Mixpanel project token for server-side billing analytics |
| `ANTHROPIC_ADMIN_API_KEY` | No | Anthropic Admin API key; when set with Mixpanel, syncs authoritative daily provider cost |
| `LAGO_API_KEY`, `LAGO_WEBHOOK_SECRET` | No | Lago credentials, with the `LAGO_API_URL` and `LAGO_ORGANIZATION_ID` of that Lago |

The zOS/Wilder compatibility routes still read some non-secret variables
until their production values are known; [docs/configuration.md](docs/configuration.md#not-moved-yet)
lists them.

---

## Authentication

**User endpoints** (balance, purchases) accept a JWT in the `Authorization: Bearer <token>` header. Both RS256 (Auth0 JWKS) and HS256 (shared secret) tokens are accepted — same token format as aura-network and aura-storage.

**Service endpoints** (`POST /v1/usage`, `/v1/usage/batch`, `/v1/usage/quote`, `/v1/usage/check`, and `POST /v1/credits/signup-grant`, `/v1/credits/daily-grant`, `/v1/credits/referral-grant`) accept only `Authorization: Bearer <token>`, where the token is a zero sign in ([zauth](https://zauth.zero.tech)) access token for zpay's audience `z-billing`. It is verified like an operator console token (EdDSA via the zauth JWKS, issuer, audience, at most 900 s lifetime, introspection; a positive introspection answer for a service caller is reused for at most 60 s, so a revocation reaches zpay within 60 s), and its identity (`sub`) must be an allowed service caller in [`settings.rs`](crates/z-billing-service/src/settings.rs). The only caller is aura-gateway (`AURA_GATEWAY`); its identity is a placeholder until filled in, so no service gets in yet. A missing, invalid, expired, wrong-audience or revoked token gets 401, a valid token from another identity gets 403, and 503 means zauth could not be reached. There is no shared secret: `X-API-Key` and `X-Service-Name` grant nothing. See [docs/configuration.md](docs/configuration.md#aura-gateway-calling-zpay) ("aura-gateway: calling zpay" and its [Decisions](docs/configuration.md#decisions)).

**Admin endpoints** (manual credit operations) use `X-Admin-Key` header.

---

## API Reference

The operator console at `/` and `/operator` works against production for authorized operators: zero sign in plus the `OPERATOR_IDENTITY_IDS` environment variable. Its live API (`/operator/api/workflows`, `/operator/api/actions/:id`) starts live-mode Stripe Checkout and Customer Portal sessions for the operator's own account; see [the live console](docs/operator-console-live.md) and [how operators are authorized](docs/operator-identity.md). The [operator billing runbook](docs/operator-billing-check.md) covers the staging-only `/operator/billing-check`. An optional, separate Stripe test account (the secrets `STRIPE_TEST_API_KEY` and `STRIPE_TEST_WEBHOOK_SECRET`, and a Pro product tagged `zpay_plan=pro` in that account) powers that test-mode page and keeps its records apart from live billing: see [Live and Stripe test mode](docs/operator-stripe-modes.md). Review the console locally against disposable fixtures with the [console runbook](docs/operator-console-run.md).

See [docs/api.md](docs/api.md) for the full API reference.
See [docs/billing-catalog.md](docs/billing-catalog.md) for the billing catalog of projects, products and product types.
See [docs/cost-observability.md](docs/cost-observability.md) for the Mixpanel
provider-cost and margin metric definitions.

---

## Architecture

| Crate | Description |
|---|---|
| **z-billing-core** | Domain types (accounts, credits, pricing, usage events) |
| **z-billing-store** | Storage layer with PostgreSQL backend (`Store` trait) |
| **z-billing-service** | Axum HTTP API server with auth, handlers, Stripe/Lago |
| **z-billing-client** | HTTP client library for service-to-service calls |
| **z-billing-lago** | Lago deployment management via Docker Compose |

---

## Storage

PostgreSQL database with three tables:

- **accounts** — User billing accounts (balance, subscription, Stripe/Lago IDs)
- **credit_transactions** — Immutable ledger of all balance changes (ULID-ordered)
- **usage_events** — Usage events for idempotency checking

Atomic operations: credit deduction uses `SELECT ... FOR UPDATE` row locking within a PostgreSQL transaction to prevent overdraft.

zpay runs no database migrations: neither a release nor the service creates tables. In production they are in schema `zpay` of the Neon database `neondb`, created by PR #82's release; every connection sets `search_path` to `zpay`, a startup check reports missing tables in the log and in `/health` (`database`), and future schema changes are hand-run scripts ([docs/configuration.md](docs/configuration.md#decisions)). The tables the store code expects are in `crates/z-billing-store/tests/fixtures/schema.sql`, which the PostgreSQL tests load into their disposable databases.

### PostgreSQL tests

`cargo test --workspace` skips the tests that need a database; they are
`#[ignore = "requires disposable PostgreSQL"]`. Run them against a throwaway
server (they create and drop their own databases on it):

```
docker run -d --rm --name zpay-test-pg -e POSTGRES_PASSWORD=postgres -p 55432:5432 postgres:16
DATABASE_URL=postgres://postgres:postgres@127.0.0.1:55432/postgres scripts/test-postgres.py
```

`scripts/test-postgres.py --list` shows the selection. A test target runs only
when every ignored test in it names PostgreSQL in its ignore reason; targets
that need live Stripe keys or a running API (`stripe_integration`, `credits`,
`live_api`) are left out.

### All CI checks in one command

`scripts/ci-check.sh build test postgres` runs what GitHub CI's "Build and
test" and "PostgreSQL tests" jobs run, except the Vercel prebuilt steps, with
throwaway PostgreSQL clusters (`scripts/with-throwaway-postgres.py`) and no
secrets. CI and the merge queue (`.aura/merge-queue.toml`) both call it, so a
new check goes in the script. `scripts/ci-check.sh --list` shows the steps.

---

## License

MIT
