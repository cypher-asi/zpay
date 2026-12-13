# Configuration: settings in code, secrets in the environment

zpay keeps its non-secret settings as constants in
[`crates/zpay-service/src/settings.rs`](../crates/zpay-service/src/settings.rs).
Only secrets are environment variables, plus one exception the user chose:
the operator list `OPERATOR_IDENTITY_IDS`
([below](#operator-identities-operator_identity_ids)). Changing a setting is a code change:
it is reviewed, tested (`settings::tests` checks every constant the way the
service does at startup) and deployed with the next green commit on `main`.

## Which values a build uses

| Where | Settings | How |
|---|---|---|
| Production (zpay.zero.tech, every Vercel deployment) | `settings::PRODUCTION` | The default. Nothing to set. |
| A developer machine | `settings::LOCAL` | `cargo run -p zpay-service --features local-dev` |
| Tests | Whatever the test needs | Build `ServiceConfig { .. }` directly, usually with `..Default::default()` |

The choice is made at compile time with the `local-dev` Cargo feature, so no
environment variable can switch production to other settings. The deploy
build (`scripts/build-vercel-prebuilt.sh`) never enables the feature, and a
release build with it does not compile. `LOCAL`
is `PRODUCTION` with checkout returning to `http://localhost:8080`, listening
on `127.0.0.1:8080` and no zOS sync.

## Production settings

The names are the former environment variables. Logs, error messages and the
operator console's readiness check still use them.

| Setting | Field in `settings.rs` | Production value | Source |
|---|---|---|---|
| `AUTH_BASE_URL` | `auth_base_url` | `https://zauth.zero.tech` | zauth serves its API on the sign-in origin (`vercel.json` routes everything to `zid-server`); `GET https://zauth.zero.tech/.well-known/jwks.json` answers with zauth's Ed25519 key. |
| `AUTH_ISSUER` | `auth_issuer` | `Some("https://zauth.zero.tech")` | Set by the user. It equals `AUTH_BASE_URL` and is written out to be explicit. zauth's production `JWT_ISSUER` must be exactly this. zauth's code default is `https://zid.zero.tech` (`zid-server/src/config.rs`), and nothing in zauth's repo sets it for production, so zauth's Vercel environment must set it. No production token's `iss` has been observed yet. |
| `AUTH_AUDIENCE` | `auth_audience` | `zpay` | zpay's token audience (docs/operator-identity.md). |
| Service callers (replaces the `ZPAY_API_KEY` secret) | `service_callers` | `[AURA_GATEWAY]`, with `AURA_GATEWAY.identity_id` = `c6f4fde9-84f5-43c0-8080-d3ea50806d9c` (`AURA_GATEWAY_IDENTITY`) | aura-gateway is the only service that calls zpay; that is its zauth service identity, posted by the user (see [aura-gateway: calling zpay](#aura-gateway-calling-zpay)). |
| `ZERO_SIGN_IN_*` | `zero_sign_in_redirect` | Off | zauth does not serve `/oauth/authorize` yet. The agreed values are ready in `ZAUTH_REDIRECT_SIGN_IN` (`https://zauth.zero.tech/oauth/authorize`, `zpay-operator`, `https://zpay.zero.tech/operator/api/sign-in/callback`); switch it on when zauth ships the flow. |
| `FRONTEND_URL` | `frontend_url` | `https://zpay.zero.tech` | zpay's public URL; zpay serves the Checkout return pages `/checkout/success` and `/checkout/cancelled` and the Customer Portal return page `/portal/returned` itself. |
| `CORS_ORIGINS` | `cors_origins` | `[]`: no cross-origin access | The operator console is same-origin. Production answered no origin before this change either (preflights from zero.tech, zos, aura and wilderworld origins got no `Access-Control-Allow-Origin`). |
| Plan products and prices (formerly `STRIPE_PRICE_PRO`, `STRIPE_PRICE_PRO_LEGACY`, `STRIPE_PRICE_CRUSADER`, `STRIPE_PRICE_SAGE`, `STRIPE_TEST_PRICE_PRO`) | `stripe_plans` (`STRIPE_PLANS`) | Plan keys and names only, no Stripe ids | Looked up in Stripe; see [Stripe plans](#stripe-plans). |
| `BILLING_CHECK_ENABLED` + `BILLING_CHECK_ORIGIN` | `billing_check_origin` | `None`: page not mounted | Production returned 404 for `/operator/billing-check` before this change. Set an `https` origin to mount it. |
| `ZOS_API_URL` | `zos_api_url` | `https://zosapi.zero.tech` | The zOS API used across the org (zos hard-codes it). Calls are made only when the secret `ZOS_API_INTERNAL_TOKEN` is set. |
| Database schema (new; never an environment variable) | `database_schema` (`DATABASE_SCHEMA`) | `zpay` | The schema in `neondb` that holds zpay's tables, created by PR #82's release; every connection sets `search_path` to it (see [Decisions](#decisions)). `LOCAL` uses it too: load the test schema into schema `zpay` of a local database (`CREATE SCHEMA zpay`, then `psql -1 -c 'SET search_path TO zpay' -f crates/zpay-store/tests/fixtures/schema.sql`). |
| `LISTEN_ADDR` | `listen_addr` | `0.0.0.0:8080` | The previous default; the Vercel function binds Vercel's port instead. |
| `MAX_BODY_BYTES` | `max_body_bytes` | 1 MiB | The previous default. |
| `REQUEST_TIMEOUT_SECONDS` | `request_timeout_seconds` | 30 | The previous default. |

The operators are not in this table: they are the environment variable
`OPERATOR_IDENTITY_IDS` ([Operator identities](#operator-identities-operator_identity_ids)).

### What a placeholder does

No production setting is a placeholder today. If one is set back to `None`:

- **No service caller identity:** every service endpoint (`/v1/usage/*`,
  `/v1/credits/*-grant`) answers 403 to a valid zauth token and 401 to
  anything else.

To fill one in, edit `PRODUCTION` in `settings.rs`, run
`cargo test -p zpay-service --lib settings` and ship it.

## Stripe plans

Code keeps no Stripe ids: no price ids and no product ids. `STRIPE_PLANS` in
`settings.rs` lists each plan's key and name, and the service finds the
plan's product in Stripe itself. It uses the key it already has:
`STRIPE_API_KEY` for live, and `STRIPE_TEST_API_KEY` for the separate test
account.

**What the user gives:** on each plan's product in the Stripe dashboard, the
metadata `zpay_plan` with the value below. Nothing is copied into code or
Vercel.

| Plan | `zpay_plan` value | Name matched when untagged | Price (the product's default price) | Checkout | Live status |
|---|---|---|---|---|---|
| Pro | `pro` | `Pro` | USD 20.00 a month | Yes | Tagged by the user |
| Crusader | `crusader` | `Crusader` | USD 60.00 a month | Yes | Tagged by the user |
| Sage | `sage` | `Z Sage` | USD 200.00 a month | Yes | Tagged by the user (Z Sage) |
| OG Pro | `og_pro` | `OG Pro` | an earlier Pro price | No: it only maps existing subscriptions to Pro | Untagged; optional |

### How a plan is found

1. zpay lists the account's active products
   (`GET /v1/products?active=true`, default prices expanded).
2. A plan's product is the one whose metadata `zpay_plan` equals the plan's
   value. Values are compared exactly after trimming spaces, so `Pro` is not
   `pro`. A product with a value that names no plan is logged and ignored.
3. If no product has that metadata, the plan's product is the untagged
   product whose name equals the plan's name, ignoring case. Tagged products
   never match by name.
4. If two or more products match, or none does, the plan is **not resolved**.
   zpay logs the reason and never guesses.
5. The plan's price is the product's **active default price**. Making a new
   price the default in the Stripe dashboard changes what checkout sells, with
   no code change.

The result is cached for each account and refreshed when a request needs it
and the copy is more than 5 minutes old. A failed lookup is retried after 30
seconds, and the last good mapping is kept in the meantime. Each lookup gives
up after 10 seconds. Nothing is looked up at startup.

### Seeing the mapping zpay resolved

- **Log:** every lookup writes one info line,
  `Stripe plan products resolved`, with `stripe_account` (`live` or `test`)
  and a `mapping` field such as
  `pro -> prod_... "Pro" (by metadata), price price_...; crusader -> ...; sage -> prod_... "Z Sage" (by metadata), price price_...; og_pro -> no product (optional; maps existing subscriptions only)`.
  A plan checkout cannot sell is also logged as an error,
  `Plan checkout is off: <reason>`. A missing `og_pro` is only a debug
  line.
- **Operator console:** the `live-readiness` read ("Check live billing
  settings") shows the same mapping under `Live plan products`, and lists
  `Pro price (live product zpay_plan=pro)` under "Not ready" when Pro cannot
  be sold.

### When a plan is not resolved

- **Checkout:** `POST /v1/subscriptions/checkout` and the zOS Pro route
  answer 503 `service_unavailable`, naming the plan and why (no product,
  several products, or no active default price). The console's
  `live-pro-subscription` answers 503 `price_unavailable`, and the test-mode
  billing check shows "Checkout unavailable". Only that plan is affected.
- **Stripe unreachable:** the same checkouts answer 503 (the public message
  doesn't repeat Stripe's error text, but the log does). Subscription webhooks
  (`customer.subscription.created`/`updated`, subscription `invoice.paid`)
  answer 503 **before** the event is recorded, so Stripe delivers them again
  later. Every other route and event works as usual.
- **No plan resolved at all** (no product tagged or named for any plan):
  subscription webhooks **change no plan and grant no allowance**, because
  every price would otherwise read as Mortal and downgrade paying
  subscribers. They log
  `No zpay plan has a Stripe product; subscription update left unapplied`.

### Mapping webhooks to plans

A subscription item or invoice line maps to a plan by its **product**
(`price.product`, or `pricing.price_details.product` on newer API versions).
Every price of a plan's product, including older prices that existing
subscribers still pay, maps to that plan. An event that names no product is
matched by price id against the plans' current default prices. A product
that belongs to no plan reads as Mortal, as an unknown price did before.
If subscribers still pay for Pro on a product that isn't tagged `pro`, tag
that product `og_pro` (or name it `OG Pro`). Otherwise their next
subscription update reads as Mortal.

## Operator identities (`OPERATOR_IDENTITY_IDS`)

The one non-secret setting read from the environment (see
[Decisions](#decisions)). It lists the zero sign in identity UUIDs allowed
to use the operator console, separated by commas; spaces around entries are
ignored. Set it in the Vercel project's environment (Production) or,
locally, in your shell. It is read once when an instance starts, so a change
reaches production with the next deployment (or a redeploy).

| Value | Result |
|---|---|
| Unset or empty | Nobody is an operator: every operator console and catalog write route answers 403. A warning is logged at startup. |
| One or more UUIDs | Those identities are operators (once their zero sign in session checks out). |
| Any entry that is not a UUID (or a value that is not Unicode) | The whole list is refused and **nobody** is an operator. The service still starts, so billing keeps working, and logs the error `OPERATOR_IDENTITY_IDS is invalid; nobody may use the operator console`, naming the bad entry, at startup and again on every refused operator request. |

Production's operator is set in the zpay Vercel project, not in this
repository. Revoking an operator: remove the UUID from the variable and
redeploy.

## Secret environment variables

These, with `OPERATOR_IDENTITY_IDS` above, are the only variables the
service reads. Set them in Vercel (Production) or, locally, in your shell.

| Variable | Needed | Purpose |
|---|---|---|
| `DATABASE_URL` | Yes: the service refuses to start without it | PostgreSQL connection string, as Vercel's Neon integration set it (store `zpay_production_db`, Postgres database `neondb`). zpay works in its schema `zpay` there and runs no migrations, so the schema must already have zpay's tables (see [Decisions](#decisions)) |
| `STRIPE_API_KEY` | For payments | Live Stripe secret key (or `.secrets/stripe.json`) |
| `STRIPE_WEBHOOK_SECRET` | For payments | Signing secret of `POST /webhooks/stripe` |
| `STRIPE_TEST_API_KEY`, `STRIPE_TEST_WEBHOOK_SECRET` | No | The separate Stripe test account (docs/operator-stripe-modes.md) |
| `PAYMENTS_INTERNAL_TOKEN` | For the payments internal API | Falls back to `INTERNAL_SERVICE_TOKEN` |
| `ZOS_API_INTERNAL_TOKEN` | For zOS Pro sync | Falls back to `INTERNAL_SERVICE_TOKEN` |
| `ADMIN_API_KEY` | No | Admin credit operations |
| `AUTH_COOKIE_SECRET` | No | zOS HS256 tokens on the routes that accept them; never operator sessions |
| `MIXPANEL_PROJECT_TOKEN` | No | Server-side analytics |
| `ANTHROPIC_ADMIN_API_KEY` | No | Daily provider cost sync |
| `LAGO_API_KEY`, `LAGO_WEBHOOK_SECRET` | No | Lago credentials (or `.secrets/lago.json`); `LAGO_API_URL` and `LAGO_ORGANIZATION_ID` travel with them because they name the self-hosted Lago those credentials belong to |
| `WILDER_PACKS_FULFILLMENT_WEBHOOK_SECRET` | For Wilder fulfilment | Signs fulfilment webhooks |

Platform variables (`RUST_LOG`, `VERCEL_*`) are not zpay settings.

No variable lets a service in. `ZPAY_API_KEY` and `SERVICE_API_KEY` are no
longer read, and an `X-API-Key` header grants nothing; services use zauth
tokens (next section). Remove both variables from the Vercel project.

## aura-gateway: calling zpay

aura-gateway ([cypher-asi/aura-gateway](https://github.com/cypher-asi/aura-gateway))
is the only service that calls zpay. It authenticates with a **zauth access
token**, never a shared secret. This section is the contract for its side.

### What aura-gateway sends

| | |
|---|---|
| Header | `Authorization: Bearer <zauth access token>`, exactly one. No `X-API-Key`, no `X-Service-Name` (both are ignored), no cookie. |
| Issuer | `https://zauth.zero.tech` (zpay's `AUTH_BASE_URL` / `AUTH_ISSUER`) |
| Audience | `zpay`: the token's `aud` must contain it and must not contain `zero-vault` |
| Subject | aura-gateway's own zauth identity UUID, `c6f4fde9-84f5-43c0-8080-d3ea50806d9c`, the value in `AURA_GATEWAY.identity_id` |
| Lifetime | At most 900 seconds (`exp - iat`), on an active zauth session |

zpay checks it like an operator console token
([operator-sign-in.md](operator-sign-in.md), `zero_sign_in.rs`): EdDSA
signature against zauth's `/.well-known/jwks.json`, issuer, audience, time
window, every zauth claim present, then `POST /v1/auth/introspect` to confirm
the session is not revoked. Only then does it compare `sub` with the allowed
service callers in `settings.rs`.

**Introspection is cached for service callers.** zauth rate-limits each
client IP to 100 requests a minute on every route, introspection included, so
introspecting each billing call would turn busy traffic into zauth 429s and
zpay 503s. For a token whose `sub` is an allowed service caller, zpay
remembers zauth's positive answer for at most 60 seconds and never past the
token's `exp` (`introspection_cache.rs`). Every other check (signature,
issuer, audience, time window) still runs on every call, so an expired token
is refused at once. A negative answer (inactive, another identity, 401/403)
and any error (429, 5xx, timeout) are never cached: the next call asks zauth
again. Operator console tokens and other identities are introspected on every
call, as before. The cache is in memory, per instance, bounded at 1024
tokens; on Vercel each instance starts empty, which only costs one
introspection. Revoking aura-gateway in zauth therefore takes up to 60
seconds to reach zpay (see [Decisions](#decisions)).

### Endpoints

| Endpoint | Used by aura-gateway for |
|---|---|
| `POST /v1/usage/check` | The credit pre-check before each provider request (synchronous) |
| `POST /v1/usage` | Debiting the actual cost after the request (background) |
| `POST /v1/usage/batch`, `POST /v1/usage/quote` | Available; same auth |
| `POST /v1/credits/signup-grant`, `/daily-grant`, `/referral-grant` | Available; same auth |

Request and response bodies are unchanged. The usage source recorded for
its events is `aura-gateway`, and its `metadata.cost_observability` is
trusted for analytics because the name now comes from its verified identity,
not from a header.

| zpay answers | Meaning | aura-gateway should |
|---|---|---|
| `401` | No token, or a token that is malformed, forged, expired, for another audience or issuer, or on a revoked session | Get a new token once and retry once; then treat billing as unavailable |
| `403` | A valid zauth token whose identity is not an allowed service caller | Not retry: the identity in zpay's `settings.rs` is missing or different |
| `503` | zpay could not reach zauth to check the token | Treat billing as unavailable (`BILLING_UNAVAILABLE`) |

### Getting a token

Keep one token in memory, renew it about 60 seconds before its `exp`, and
never send one with less than 30 seconds left. The credential aura-gateway
holds is its own signing key for zauth, not anything zpay knows.

**How aura-gateway gets a token (zauth service clients).** zauth's change is
landed in cypher-asi/zauth `main` with the audience `zpay` (`b6b3166` PKCE,
`fca9c53` and `f5a2b98` service tokens, `e6a4bef` the audience rename) and
live on https://zauth.zero.tech (`7db2ff4`). Nothing is left to push to
zauth. zauth's own description is its `docs/integration/service-clients.md`,
its runbook `docs/integration/service-token-setup.md`. Branch
`aura/zauth-service-tokens-zpay-eng222` of this repo (head `7fe45a7`: PKCE
`cef0642`, service tokens `ef1e9d6`, then the hand-off commit) keeps the same
change as a reference, with a `HANDOFF.md` of the user's steps; it never goes
to zpay `main`.

1. aura-gateway's zauth identity is a **service client**: an entry in zauth's
   `SERVICE_CLIENTS` setting,
   `[{"client_id":"aura-gateway","identity_id":"<uuid>","audience":"zpay"}]`.
   A registered identity only ever gets `zpay` tokens. zauth refuses it
   any person sign-in (email, OAuth, wallet, or machine sign-in without the
   audience) with 403.
2. It signs in with its zid machine key (ML-DSA-87, zid 0.9, epoch 0; not
   Ed25519):
   - It calls `GET /v1/auth/challenge?machine_id=<uuid>`.
   - It signs the challenge's canonical form under the signing context
     `(Machine, "zauth-machine-challenge")`.
   - It sends `POST /v1/auth/login/machine` with
     `{"challenge_id", "machine_id", "signature", "audience": "zpay"}`
     (hex signature).
   - The answer is `{access_token, refresh_token, session_id, machine_id, expires_at}`.
3. The access token has:
   - `aud: ["zpay"]` only, `capabilities: []`
   - `sub` = the service identity
   - zauth's full claim set, with `iat` = `nbf`
   - a lifetime of `min(ACCESS_TOKEN_EXPIRY_SECONDS, 900)`
   - zauth's normal issuer and signing keys
4. `POST /v1/auth/refresh` `{refresh_token, session_id, machine_id}` renews it.
   The new token keeps `zpay`, and the refresh token rotates, with
   reuse detection. On any refresh error aura-gateway signs in again.
5. `POST /v1/auth/introspect` accepts these tokens and answers
   `{"active": true, "identity_id": "<sub>"}` while the session is live and
   the entry is registered. Every other zauth route refuses them. zauth does
   not count registered services against its per-identity request limit
   (1000/hour) on introspection, because zpay introspects on every call.
6. Revocation: any of the following makes the token inactive at zpay's next
   introspection (within 60 seconds, because zpay caches positive answers;
   see above), and refresh and sign-in are refused:
   - setting `"disabled": true` on the entry (the service stays unable to
     sign in as a person)
   - removing the entry
   - revoking the session or machine key
   - freezing the identity

**Creating aura-gateway's identity (operator, from a zauth checkout):**

```sh
cargo run -p zid-client -- --server https://zauth.zero.tech \
  create-service-identity --name aura-gateway --audience zpay \
  --out aura-gateway.credential
```

The command does three things:

- It creates the identity with one machine key. The identity's Neural Key
  is used once and dropped, so rotation means a new identity.
- It prints the identity's UUID and the `SERVICE_CLIENTS` entry.
- It writes a 0600 env file with `ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID` and
  the secret `ZAUTH_MACHINE_KEY`: the 32-byte machine key seed as 64 hex
  digits, which are exactly aura-gateway's settings.

To check a deployment, with those settings in the environment, run
`cargo run -p zid-client -- --server https://zauth.zero.tech service-token --audience zpay`.
It prints a token.

### Turning it on

1. zauth's service client change is merged and live. aura-gateway's identity
   exists (`c6f4fde9-84f5-43c0-8080-d3ea50806d9c`). The user sets zauth's
   Production `SERVICE_CLIENTS` to
   `[{"client_id":"aura-gateway","identity_id":"c6f4fde9-84f5-43c0-8080-d3ea50806d9c","audience":"zpay"}]`
   (or changes an earlier entry's `audience` to `zpay`) and redeploys zauth. zauth's `JWT_ISSUER` must equal
   zpay's `AUTH_ISSUER`, `https://zauth.zero.tech` (zauth's code default is
   `https://zid.zero.tech`, so zauth's Production environment must set
   `JWT_ISSUER=https://zauth.zero.tech`).
2. Put that identity UUID in `AURA_GATEWAY.identity_id` in
   `crates/zpay-service/src/settings.rs`, run
   `cargo test -p zpay-service --lib settings` and ship. **Done:**
   `c6f4fde9-84f5-43c0-8080-d3ea50806d9c`.
3. aura-gateway replaces its old shared API key and its `x-api-key` header with
   the bearer token above, and deploys. The change is built: branch
   `aura/aura-gateway-zauth-zpay-eng222` of this repo (head `8ae0b1e`) holds
   it as `9e18f67` on top of aura-gateway's `main` (`ebf0f18`), with a hand-off
   commit (`PR.md` and `HANDOFF.md`, the user's push, env and deploy steps)
   that stays out of aura-gateway (and the branch never goes to zpay `main`). Its settings are `ZPAY_URL` (the
   renamed billing URL setting), `ZAUTH_URL`, `ZAUTH_IDENTITY_ID`,
   `ZAUTH_MACHINE_ID` and the secret `ZAUTH_MACHINE_KEY`; its old shared API
   key setting is gone; it asks for `audience: "zpay"` in the login
   request and refuses a token whose `aud` lacks it. It fails closed: while
   billing is unavailable (403, 503, a second 401, zauth down) the pre-check
   answers `503 BILLING_UNAVAILABLE`, as it did for outages before.

Step 2 is done, and zpay requires the audience `zpay`, so a valid
aura-gateway token is let in. Until step 1's `SERVICE_CLIENTS` and step 3 are
live, aura-gateway sends no such token and every service endpoint
refuses it (401 without a token, 403 for another identity).

## Not moved yet

The zOS and Wilder compatibility routes (docs/payments-compatibility.md) still
read these non-secret variables. Their production values are unknown and
they drive live payments, so moving them blind could switch a payment flow off
or change what customers are charged or granted:

`STRIPE_ZERO_PRO_PRICE_ID`, `STRIPE_CREDIT_TIER_<TIER>_PRICE_ID`,
`CREDITS_PER_USD_CENT`, `CREDITS_CHECKOUT_SUCCESS_URL`,
`CREDITS_CHECKOUT_CANCEL_URL`, `WILDER_PACKS_SCHEDULER_ENABLED`,
`WILDER_PACKS_WILD_EXECUTE_WEBHOOK_URL`, `WILDER_PACKS_FULFILLMENT_WEBHOOK_URL`,
`WILDER_PACKS_DAILY_RESET_HOUR_UTC`, `WILDER_PACKS_AUTOBUY_DELAY_MINUTES`,
`AUTH_AUTH0_DOMAIN`, `AUTH_AUTH0_AUDIENCE`, `SIGNUP_GRANT_CREDITS`,
`REFERRAL_GRANT_CREDITS`, `DAILY_GRANT_MORTAL`, `DAILY_GRANT_PRO`,
`DAILY_GRANT_CRUSADER`, `DAILY_GRANT_SAGE`.

`SANDBOX_BROWSER_FIXTURE_PATH` is a hook for the local browser suite only.

## When zpay's tables are missing

zpay runs no migrations: in production its tables are in schema `zpay` of
`neondb`, created by PR #82's release (see [Decisions](#decisions)), and
every zpay connection works in that schema. At startup the service and the
Vercel function check that the session's `search_path` is `zpay`, that the
schema exists and the role in `DATABASE_URL` may use it, and that every table
zpay uses is there and can be selected from and inserted into
(`zpay_store::database::check_schema`). The outcome is logged (an
`ERROR` line beginning "zpay cannot use its tables" names what is wrong and
the `GRANT` to run when a privilege is missing) and reported as `database`
in `GET /health`: `"ok"`, or the problem, as checked when that instance
started. A failed check does not stop the service, and `status` stays
`"ok"`; `scripts/check-vercel-health.sh` prints the detail after each
deploy, as a warning when it is not `ok`.

If the tables are missing, routes that never touch the database keep
working: `/health`, the checkout and portal return pages, the operator
console shell, sign-in (`/operator/api/sign-in*`), the signed-out answer of
`/operator/api/session`, and every request turned away before its handler
(missing or invalid tokens, bad signatures). Everything that reads or writes
billing data answers an error ("relation ... does not exist"), typically 500:

- **Stripe and Lago webhooks:** `POST /webhooks/stripe`,
  `/webhooks/stripe/test` and `/webhooks/lago` fail once the signature is
  checked, because recording the event (`processed_webhooks`) fails. Stripe
  retries and eventually disables the endpoint; no payment is credited.
- **Checkout and portal:** `POST /v1/subscriptions/checkout`,
  `/v1/subscriptions/portal`, `/v1/credits/purchase`,
  `/api/credits/checkout-session` and the console's checkout and portal
  actions read or save the account and Stripe customer first.
- **Accounts, balances and credits:** `/v1/accounts*`, `/v1/credits/*`
  (balance, transactions, auto-refill, admin add, signup, daily and
  referral grants), `/v1/payments`, `/v1/subscriptions/me`,
  `/ws/balance`, `/api/credits/balance` and `/api/credits/debit`.
- **Usage:** `POST /v1/usage`, `/v1/usage/batch`, `/v1/usage/quote`,
  `/v1/usage/check`.
- **Operator console reads and actions:** `/operator/api/workflows` and
  `/operator/api/actions/:id` (the operator's account, balance and
  subscription), the catalog (`/v1/catalog/*` and
  `/operator/api/catalog/*`) and `/operator/billing-check/*`.
- **zOS compatibility routes:** `/api/subscriptions/*`,
  `/api/payment-methods*` (customer lookup), `/api/wilder-packs/autobuys*`,
  `/internal/orders`, `/internal/wilder-packs/run-scheduler` and
  `scheduler-status`, `/internal/billing/top-og-candidates` and
  `/internal/billing/subscription-payments`.

## Decisions

- **Production uses schema `zpay`; no migrations run on deploy** (decided
  by the user). zpay's tables in production are the ones PR #82's release
  created in schema `zpay` of `neondb` (the Postgres database in the Vercel
  Neon store `zpay_production_db`, which `DATABASE_URL` names), from the
  migrations 0001-0018 that `crates/zpay-store/tests/fixtures/schema.sql`
  holds, with their records in `zpay._sqlx_migrations`. The same database
  holds other software's tables (zauth's zid in `public`, Neon Auth in
  `neon_auth`); zpay touches only its own schema. The schema is the
  `database_schema` setting (`settings.rs`), not a secret. Every connection
  of the service and the Vercel function sets `search_path` to it in the
  startup packet (`zpay_store::database::connect_options`). Neon's
  pooler refuses that startup option, so a Neon `-pooler` host in
  `DATABASE_URL` is replaced by its direct host, which takes the same
  credentials; the function keeps at most four connections per instance.
  zpay creates no tables and runs no migrations: the user removed the SQL
  migration files, `migrate.rs`, the long-running service's migration at
  startup and the release's migrate step with its guards (PR #84), and that
  stays. **Future schema changes are hand-run scripts:** SQL written for the
  change, reviewed, and run against `neondb` by someone with access, before
  the code that needs it is deployed. Each such script also updates
  `tests/fixtures/schema.sql` so tests match production. Never drop schema
  `zpay`: it holds production's billing data. (This replaces the decision of
  the same day that production had no zpay tables, made when zpay looked in
  `public`, and the guarded drop script for schema `zpay`, now removed.)
  Until the Aura GitHub App can push workflow changes,
  `.github/workflows/ci.yml` still has the migrate step; `zpay-migrate` is a
  placeholder that contacts no database and exits 0, so that step changes
  nothing.
- **Tests create their own tables, in test-only setup** (decided by COO9).
  Tests and the bridge smoke test create the tables they need themselves,
  from `crates/zpay-store/tests/fixtures/schema.sql`, in their own
  disposable databases: `#[sqlx::test(migrations = false, fixtures(...))]`,
  `sqlx::raw_sql(include_str!(...))` in test helpers (both in `public`, with
  pools the tests open themselves), and `psql -f` into schema `zpay` in
  `scripts/test-vercel-bridge.py` against its private throwaway cluster, so
  the real function finds them where production keeps them. That setup stays
  out of the service, the Vercel function, the release and anything that
  touches production: no non-test code includes the file, the deploy job
  never runs it, and it must not be used to create tables in production.
  This also replaces the advice in PR #81 to swap the GitHub secret for a
  direct URL naming a database `zpay_production_db` (no such Postgres
  database exists; the Vercel Neon store has that name and the database
  inside it is `neondb`, which the secret names correctly).
- **The operators are an environment variable, an exception to settings in
  code.** The user chose to keep `OPERATOR_IDENTITY_IDS` in the zpay Vercel
  project's environment rather than as a constant in `settings.rs`, so who
  operates billing can change without a code change and no operator identity
  is committed to the repository. It is the only non-secret setting read from
  the environment; every other setting stays in code. Unset or empty means
  nobody. A malformed value fails closed (nobody, not "everybody" and not
  "the valid entries"), is logged as an error naming the bad entry, and does
  not stop the service from starting: refusing to start over the operator
  list would take customer billing and Stripe webhooks down with the console.
- **zauth is the only way a service gets in; no backdoor between services.**
  zpay used to let in any request whose `X-API-Key` matched `ZPAY_API_KEY`
  (or `SERVICE_API_KEY`). A shared secret like that is a second, weaker door
  next to zauth: it never expires, cannot be revoked per caller, names no
  caller (anyone could send any `X-Service-Name`), and leaks with every copy
  of the deployment's environment. It is removed. A service now proves who it
  is to zauth with its own key and presents a short-lived, revocable zauth
  token for zpay's audience, checked like an operator's. The allowed
  service identities are code in `settings.rs`, reviewed like any change;
  nothing in the environment or the request can add one.
- **Same audience as the operator console, separate allowlists.** Service
  tokens use zpay's audience `zpay`. An operator identity is not a
  service caller and a service identity is not an operator unless it is
  listed in both, which nobody should do.
- **zpay's token audience is `zpay`** (decided by the user). It replaced
  the audience of zpay's former name, along with every other use of that
  name in this repository, before any service caller held a token. zauth
  must issue `zpay` tokens to aura-gateway and to the `zpay-operator`
  client.
- **Service-caller introspection is cached for up to 60 seconds.** zauth
  limits each client IP to 100 requests a minute on all routes, introspection
  included, and aura-gateway fails closed on zpay's 503, so introspecting
  every billing call would block aura-gateway's users under heavy traffic.
  zpay caches zauth's positive introspection answer for service-caller tokens
  only, for at most 60 seconds and never past the token's `exp`. Negative
  answers and errors are never cached. The cost: revoking a token or
  disabling aura-gateway in zauth takes up to 60 seconds to reach zpay (per
  Vercel instance, each with its own cache). Operator console tokens are
  still introspected on every request: they are few, and an operator's
  revocation takes effect at once. The cache is per instance, in memory,
  bounded at 1024 tokens; nothing is shared between instances or persisted.
- **aura-router, aura-os and aura-swarm are deprecated.** aura-gateway is the
  only caller; the allowlist holds only `AURA_GATEWAY`.
- **Compile-time profile, not a runtime switch.** `local-dev` is a Cargo
  feature, so production cannot be pointed at other settings by an
  environment variable. Tests build `ServiceConfig` directly.
- **Placeholders keep features off.** Unknown values that grant access are
  empty, never guessed.
- **Stripe plans are found in Stripe, not copied into code.** Code keeps a
  key and a name per plan (`STRIPE_PLANS`). The service lists the account's
  active products and takes the one whose metadata `zpay_plan` equals the
  key: `pro`, `crusader`, `sage`, `og_pro`. The values are lowercase and
  compared exactly after trimming spaces. Only when no product carries the
  metadata does it fall back to the product name, ignoring case. It then uses
  that product's active default price. Two matches or none refuse that plan's
  checkout and are logged; zpay doesn't guess. This replaced hand-copied
  `price_...` ids (and briefly planned product ids): the user only tags
  products in the dashboard.
- **The plans on sale are Pro, Crusader and Sage.** The user tagged the live
  products `pro` (USD 20 a month), `crusader` (USD 60) and `sage` (Z Sage, USD
  200). `og_pro` is not sold. It is kept, untagged, only so that
  subscriptions on an earlier Pro product (tagged `og_pro` or named
  `OG Pro`) keep mapping to Pro. When it is missing, nothing is blocked
  and only a debug line is logged.
- **The earlier Pro plan is OG Pro (`og_pro`).** At the user's request its
  `zpay_plan` value was renamed from `legacy_pro` to `og_pro`, and its
  fallback product name from `Legacy Pro` to `OG Pro`, so the value and the
  name read the same in logs and in the console's live-settings check. No
  live product was tagged or named for this plan, so the rename unmaps no
  subscriber. An earlier Pro product must now be tagged `og_pro` (or named
  `OG Pro`); `legacy_pro` is reported as an unrecognized value.
- **Refresh on demand, not on a timer.** The mapping is refreshed by the first
  request that needs it once it is 5 minutes old. zpay runs as a Vercel
  function, where a background timer doesn't run between requests, and this
  way startup and tests never wait on Stripe. A new default price is picked up
  within 5 minutes.
- **Webhooks map by product.** Every price of a plan's product, old or new,
  maps to that plan. When Stripe can't be asked, plan webhooks answer 503
  before the event is claimed, so Stripe retries instead of the event being
  lost or misread.
- **No resolved plan never downgrades.** With no plan product found at all,
  subscription webhooks leave accounts as they are rather than mapping every
  price to Mortal.
- **The console's Pro action still requires USD 20.00.** `live-pro-subscription`
  promises "USD 20.00 monthly" on screen, so it still checks the looked-up
  price at Stripe and refuses any other amount. Changing Pro's price in Stripe
  changes `POST /v1/subscriptions/checkout` right away, but the console's Pro
  action needs a code change to its wording and check.
- **Catalog link names are kept.** The billing catalog's `stripe_price_env`
  link keeps the key `STRIPE_PRICE_PRO` as a stable name; no setting holds a
  price any more.
- **Compatibility settings wait for their values** (above).
- **The Customer Portal returns to `/portal/returned`.** It used to return to
  `FRONTEND_URL` + `/settings`, which zpay does not serve, so people leaving
  the portal on zpay.zero.tech saw a 404. No other zpay page fits: the
  operator console needs a sign-in and the billing check is not mounted in
  production. The new page matches the Checkout return pages: static, no
  links, neutral copy (it does not claim anything changed, since a redirect is
  no evidence) and "you can close this tab". Both portal routes,
  `POST /v1/subscriptions/portal` and the console's `live-billing-portal`,
  build the address with `checkout_pages::portal_return_url`, and
  `tests/portal_return.rs` requests the sent `return_url` from the router.
