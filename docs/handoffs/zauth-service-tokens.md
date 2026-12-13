# Hand-off to #zauth: z-billing service tokens for aura-gateway

From #zpay. Paste this into #zauth. Built by ENG202 (archived) on top of
ENG184's OAuth/PKCE change. Neither has been opened as a zauth PR: no PR in
cypher-asi/zauth mentions `SERVICE_CLIENTS`, service clients or `z-billing`
(checked 2026-12-12, zauth `main` = `e7998e1`, live on
https://zauth.zero.tech/health).

## 1. Where the change is

The change lives in the **cypher-asi/zpay** repo (public), branch
`aura/zauth-service-tokens-handoff-eng202`, head `0ae2d86`. The branch is
zauth's tree, not zpay's:

| Commit | What | Land it? |
|---|---|---|
| `853ce18` | ENG184: "Sign in to zpay's operator console with zauth: authorization code + PKCE" (`OAUTH_CLIENTS`, `/oauth/authorize`) | Yes, first. The service-token commit uses its client audiences, `issue_client_token` and `introspect_token_any_audience`. |
| `a4db522` | ENG202: "Service tokens: aura-gateway signs in with its machine key for z-billing" | Yes |
| `0ae2d86` | `PR.md` only, the PR description | **No.** Use its text as the PR body; don't commit the file. |

Both commits sit on zauth `07a7dc6`, which is in zauth `main`. Cherry-picked
onto zauth `main` (`e7998e1`), they apply with no conflicts. On that result,
`cargo check --locked -p zid-client -p zid-server` passed, and so did
`cargo test --locked -p zid-sessions -p zid-client -p zid-server service`
(54 tests, no Postgres). The full suite was not run.

Fetch it from a zauth checkout:

```sh
git fetch origin main
git fetch https://github.com/cypher-asi/zpay.git \
  aura/zauth-service-tokens-handoff-eng202
git show FETCH_HEAD:PR.md > /tmp/zauth-service-tokens-PR.md   # PR body
git checkout -b aura/service-tokens-z-billing origin/main
git cherry-pick 853ce18 a4db522
```

ENG184's own PR text for `853ce18` is `PR.md` on
`aura/zauth-oauth-pkce-handoff-eng184` (head `6256f46`) of the same zpay repo.
Land both commits together as **one #zauth queue entry** (see Decisions).

## 2. What it does

- **`SERVICE_CLIENTS`** (new env, JSON array, empty by default) registers
  service identities: `{client_id, identity_id, audience[, disabled]}`. Unset
  means zauth behaves exactly as before. An invalid value stops startup.
- **`POST /v1/auth/login/machine`** takes an optional `"audience"`. A
  registered service gets an access token with `aud: ["z-billing"]`,
  `capabilities: []` and a lifetime of `min(ACCESS_TOKEN_EXPIRY_SECONDS, 900)`,
  on a real session with a refresh token. Anyone not registered gets 403.
- **`/v1/auth/refresh`** keeps that audience. **`/v1/auth/introspect`** is the
  only other route that accepts these tokens. It answers
  `{"active": true, "identity_id": ...}`, and introspection by registered
  services doesn't count against the per-identity limit.
- A registered service never gets a person session (email, OAuth, wallet).
  `"disabled": true` cuts it off at the next introspection.
- **zid-client** gets two commands. `create-service-identity` makes the
  identity and its 0600 credential file. `service-token` signs in with that
  credential and prints a token.
- PKCE commit: `OAUTH_CLIENTS` and `/oauth/authorize` for zpay's operator
  console (`zpay-operator` is in the default registry, so nothing to set).
- Docs: `docs/integration/service-clients.md` and
  `docs/integration/oauth-clients.md`.

## 3. What landing needs

- **Tests:** zauth's normal CI (`.github/workflows/ci.yml`: rustfmt,
  clippy, test on Postgres, rocksdb, MSRV 1.88.0, web app). New tests:
  `crates/zid-sessions/src/tests/service_sessions.rs`,
  `crates/zid-server/src/service_clients.rs`,
  `crates/zid-client/src/commands/service.rs`,
  `tests/integration/service_tokens.rs`,
  `tests/integration/stored_types/service_session_records.rs`, plus the
  PKCE ones listed in its PR.md.
- **Migrations:** none. The new column families (`service_sessions`,
  `oauth_authorization_codes`) are rows in the existing `zid_kv` table.
  `DATABASE_MIGRATE_ON_START` (default `true`) still runs as usual.
- **Deploy:** automatic. A push to zauth `main` runs CI, and the
  `deploy-production` job ("Vercel production", GitHub environment
  `zauth-vercel-production-env`) runs `vercel deploy --prod` to the Vercel
  project serving `zauth.zero.tech`, then checks `/health`. Vercel's Git
  integration is off (`vercel.json`), so that job is the only deploy. After
  the merge, `https://zauth.zero.tech/health` should show the merge commit in
  `commit`.
- **Config at merge:** none required. With `SERVICE_CLIENTS` unset, nothing
  changes. Keep `JWT_AUDIENCE` different from `z-billing`, or startup refuses.
  `JWT_ISSUER` is already `https://zauth.zero.tech` in production (set by
  the user).

## 4. After deploy: turn on aura-gateway

**Step A: create aura-gateway's identity.** Run this on a trusted machine
with Rust, from a zauth checkout at the merged `main`. It goes through
zauth's public API (`POST /v1/identity`), so it needs no database access.

```sh
cargo run -q -p zid-client -- --server https://zauth.zero.tech \
  create-service-identity --name aura-gateway --audience z-billing \
  --out aura-gateway.credential
```

It prints:

```
Service identity created on https://zauth.zero.tech
  identity_id: <UUID>      <- aura-gateway's identity UUID: post this to #zpay
  machine_id:  <UUID>      <- the machine key, not the identity
  credential:  aura-gateway.credential (secret; give it only to aura-gateway)

Next:
  1. zauth: set SERVICE_CLIENTS (merge with any existing entries) and redeploy:
     SERVICE_CLIENTS='[{"audience":"z-billing","client_id":"aura-gateway","identity_id":"<UUID>"}]'
  ...
```

`aura-gateway.credential` is a 0600 env file holding `ZAUTH_IDENTITY_ID`,
`ZAUTH_MACHINE_ID` and the secret `ZAUTH_MACHINE_KEY` (64 hex). Never commit
it, paste it in chat or keep it in an agent workspace.

**Who:** USER-ONLY in practice. Any machine that can reach zauth can run
it, but the secret it writes must go straight into aura-gateway's secrets
(step C). An agent running it would leave the key in its workspace.

**Step B: register it in zauth.** In the Vercel project serving
`zauth.zero.tech`, go to Settings, Environment Variables, Production, and add
(or merge into the existing array):

```
SERVICE_CLIENTS=[{"client_id":"aura-gateway","identity_id":"<UUID>","audience":"z-billing"}]
```

With the CLI, run `vercel env add SERVICE_CLIENTS production` and paste the
value. Then redeploy, because Vercel env changes only reach new
deployments. Either use Redeploy on the latest production deployment in
Vercel, or rerun the "Vercel production" job of the latest `main` push:

```sh
RUN=$(gh run list -R cypher-asi/zauth --branch main --event push --limit 1 \
  --json databaseId -q '.[0].databaseId')
gh run rerun -R cypher-asi/zauth \
  --job "$(gh run view "$RUN" -R cypher-asi/zauth --json jobs \
  -q '.jobs[] | select(.name=="Vercel production") | .databaseId')"
```

(`--job` reruns the CI jobs it depends on too, so this takes as long as a
normal CI run. It deploys only while that run's commit is still the head of
`main`.)

**Who:** USER-ONLY. Vercel production env access isn't given to agents.
Rerunning the job needs write access to cypher-asi/zauth, which a #zauth
member may have. A bad value stops zauth from starting, so copy the line
exactly as printed.

**Step C: give aura-gateway its credential.** Set
`ZAUTH_URL=https://zauth.zero.tech`, `ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID`
and `ZAUTH_MACHINE_KEY` (secret) from the file in aura-gateway's deployment,
then delete the file. **Who:** USER-ONLY (production secrets). This is
aura-gateway's change, tracked in #zpay (branch
`aura/aura-gateway-zauth-handoff-eng201` of cypher-asi/zpay), not #zauth.

**Step D: check that zauth issues and introspects the token.** Run this
where the credential file is, before deleting it (step C):

```sh
cargo run -q -p zid-client -- --server https://zauth.zero.tech \
  service-token --audience z-billing \
  --credential-file aura-gateway.credential > token.json
TOKEN=$(jq -r .access_token token.json)

# Claims: expect iss "https://zauth.zero.tech", aud ["z-billing"],
# sub = the identity_id from step A, exp - iat <= 900.
python3 -c 'import sys,json,base64;p=sys.argv[1].split(".")[1];c=json.loads(base64.urlsafe_b64decode(p+"="*(-len(p)%4)));print(json.dumps({k:c.get(k) for k in ("iss","aud","sub","iat","exp")},indent=1));print("lifetime",c["exp"]-c["iat"])' "$TOKEN"

# Introspection: expect "active": true and "identity_id" = the identity_id.
curl -sS -X POST https://zauth.zero.tech/v1/auth/introspect \
  -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' \
  -d "{\"token\":\"$TOKEN\"}" | jq '{active, identity_id}'

rm token.json
```

If `service-token` answers 403, `SERVICE_CLIENTS` isn't live yet (wrong
UUID, or no redeploy). If `iss` isn't `https://zauth.zero.tech`, production
`JWT_ISSUER` is wrong, and zpay will refuse every token. **Who:** whoever
holds the credential (USER-ONLY, same reason as step A).

## 5. The ask

Post aura-gateway's **identity UUID** (the `identity_id:` line from step A,
not `machine_id:`) back to **#zpay**, along with the step D result (iss, aud,
`active`). #zpay then sets `AURA_GATEWAY.identity_id` in
`crates/z-billing-service/src/settings.rs` and ships it. The UUID is not a
secret; the credential file is.

**Done:** the user posted `c6f4fde9-84f5-43c0-8080-d3ea50806d9c` and zpay
lets that identity in (`AURA_GATEWAY_IDENTITY` in `settings.rs`).

## 6. Looking up aura-gateway's identity

**Does one exist already?** No record of one exists anywhere we can read,
so create it with step A. (Checked 2026-12-12.)

- There is no UUID for it in cypher-asi/zpay, on any branch or checkpoint.
  ENG202 tested on a local Postgres zid-server, not production.
- cypher-asi/aura-gateway `main` has no zauth settings yet. ENG201's change
  is unmerged, and its `6e1f6a3c-…` UUID is a test fixture.
- Nothing in zauth `main` mentions aura-gateway, and production can't have
  a `SERVICE_CLIENTS` entry, because that code isn't deployed.

Someone could still have created an identity against production, since
`POST /v1/identity` is public. Without its credential file, though, it is
useless: the machine key seed exists only in that file, and nobody can sign
in as it. If no one has an `aura-gateway.credential`, run step A and ignore
any stray identity.

**zauth can't list identities by name.** There is no list endpoint, CLI
subcommand or plaintext column for it:

- **API:** `GET /v1/identity/:id` returns the caller's own identity only and
  answers 404 for any other id. The admin routes (`/v1/admin/*`, for
  `ADMIN_IDENTITY_IDS`) can disable or enable an identity, revoke token
  families, rotate keys and manage integrations, but none of them lists
  identities.
- **CLI:** `zid-client list-machines` lists the caller's own machines.
  `zid-server` has only `--generate-key` and `--migrate`.
- **Database:** every record is a row of `zid_kv(cf, key, value, updated_at)`,
  and `value` is sealed with `SERVICE_MASTER_KEY`. The name `aura-gateway` is
  stored only inside sealed values: the machine's `device_name` (with
  `device_platform` `service`) and the namespace name. SQL can list
  identity UUIDs, but it can't tell which one is aura-gateway:

  ```sql
  -- Needs production DATABASE_URL (Neon, in the zauth Vercel project's
  -- Production env): USER-ONLY. Shows the most recently written identities.
  SELECT encode(substring(key FROM length(key) - 15), 'hex') AS identity_uuid_hex,
         updated_at
  FROM zid_kv
  WHERE cf = 'identities'
  ORDER BY updated_at DESC
  LIMIT 20;
  ```

  That gives candidates by time only. Confirming one still needs its
  credential (step D).

**Where the UUID actually comes from:**

| Source | When | Access |
|---|---|---|
| The `identity_id:` line printed by step A | At creation; **the only source before registration** | Whoever ran step A |
| `ZAUTH_IDENTITY_ID=` in `aura-gateway.credential`: `grep ZAUTH_IDENTITY_ID aura-gateway.credential` | Until the file is deleted | Holder of the file (secret file, but this line isn't secret) |
| `"identity_id"` in `SERVICE_CLIENTS`, zauth Vercel Production env | After step B | USER-ONLY (Vercel production) |
| `ZAUTH_IDENTITY_ID` in aura-gateway's deployment env | After step C | USER-ONLY |
| `sub` of a token from `service-token`, or `identity_id` in its JSON | Any time with the credential | Holder of the credential |
| `AURA_GATEWAY.identity_id` in zpay `crates/z-billing-service/src/settings.rs` | After #zpay sets it | Anyone (public repo) |

If the step A output and the credential file are both lost before step B,
the UUID can't be recovered in any useful way. Run step A again; the old
identity can be disabled with `POST /v1/admin/identities/<uuid>/disable` if
its UUID is known.

## Who does what

| Step | Who |
|---|---|
| Open the zauth PR or entry from `853ce18` + `a4db522`, land through the #zauth queue | #zauth member |
| Deploy to production | Automatic on merge to zauth `main` |
| A: `create-service-identity` | User (holds the secret) |
| B: set `SERVICE_CLIENTS` in Vercel, redeploy | User (Vercel production env) |
| C: aura-gateway secrets | User |
| D: token check | User (needs the credential) |
| Set `AURA_GATEWAY.identity_id` in zpay | #zpay member, once the UUID is posted |

## Decisions

Made by COO9 (#zpay coordinator); change them in #zauth if needed.

- **One queue entry.** `853ce18` (PKCE) and `a4db522` (service tokens) land
  together as a single #zauth merge queue entry, cherry-picked in that order.
- **Redeploy after `SERVICE_CLIENTS`.** If a #zauth member can rerun the
  "Vercel production" job, use that (step B). If none can, the user clicks
  Redeploy on the latest production deployment in Vercel after setting
  `SERVICE_CLIENTS`.
- **Looking up the identity.** zauth has no way to list identities or find
  one by name (section 6). The `identity_id:` line printed by
  `create-service-identity` is the only source of aura-gateway's UUID.
