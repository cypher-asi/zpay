# Hand-off to #zauth: zpay service tokens for aura-gateway

From #zpay. The zauth side is **landed and live**: #zauth merged it into
cypher-asi/zauth `main` with zpay's audience `zpay`, and
https://zauth.zero.tech runs it (`7db2ff4`, checked 2026-12-13). Nothing is
left to push to zauth. What remains is the user's: set `SERVICE_CLIENTS` in
zauth's Production env and redeploy zauth (step B), then aura-gateway's side
(step C).

## 1. Where the change is

| zauth `main` commit | What |
|---|---|
| `b6b3166` | Sign in to zpay's operator console with zauth: authorization code + PKCE (`OAUTH_CLIENTS`, `/oauth/authorize`) |
| `fca9c53`, `f5a2b98` | Service tokens: aura-gateway signs in with its machine key |
| `e6a4bef` | The audience renamed to `zpay` |

zauth's own runbook is its `docs/integration/service-token-setup.md` and
`scripts/setup-aura-gateway-token.sh`.

The earlier hand-off branches of this repo are replaced by ENG222's, each with
a `HANDOFF.md` holding the user's steps:

- `aura/zauth-service-tokens-zpay-eng222`, head `7fe45a7`: zauth's tree,
  kept for reference only (already in zauth `main`); its `HANDOFF.md` has the
  `SERVICE_CLIENTS` steps.

  | Commit | What |
  |---|---|
  | `cef0642` | Sign in to zpay's operator console with zauth: authorization code + PKCE |
  | `ef1e9d6` | Service tokens: aura-gateway signs in with its machine key for zpay |
  | `7fe45a7` | Hand-off only: `PR.md` and `HANDOFF.md`, never pushed to zauth |

- `aura/aura-gateway-zauth-zpay-eng222`, head `8ae0b1e`: aura-gateway's
  change, still to be pushed to cypher-asi/aura-gateway; its `HANDOFF.md` has
  the push, env and deploy steps.

  | Commit | What |
  |---|---|
  | `9e18f67` | feat(billing): call zpay with aura-gateway's own zauth token (on aura-gateway `main`, `ebf0f18`); push this one |
  | `8ae0b1e` | Hand-off only: `PR.md` and `HANDOFF.md`, never pushed to aura-gateway |

## 2. What it does

- **`SERVICE_CLIENTS`** (new env, JSON array, empty by default) registers
  service identities: `{client_id, identity_id, audience[, disabled]}`. Unset
  means zauth behaves exactly as before. An invalid value stops startup.
- **`POST /v1/auth/login/machine`** takes an optional `"audience"`. A
  registered service gets an access token with `aud: ["zpay"]`,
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

## 3. Deploy and config

- **Deployed:** zauth deploys every push to its `main` through its
  "Vercel production" job; `https://zauth.zero.tech/health` shows the commit.
- **Migrations:** none. The new column families (`service_sessions`,
  `oauth_authorization_codes`) are rows in the existing `zid_kv` table.
- **Config:** with `SERVICE_CLIENTS` unset, nothing changes. Keep
  `JWT_AUDIENCE` different from `zpay`, or startup refuses. `JWT_ISSUER` is
  already `https://zauth.zero.tech` in production (set by the user).

## 4. After deploy: turn on aura-gateway

**Step A: create aura-gateway's identity.** Run this on a trusted machine
with Rust, from a zauth checkout at the merged `main`. It goes through
zauth's public API (`POST /v1/identity`), so it needs no database access.

```sh
cargo run -q -p zid-client -- --server https://zauth.zero.tech \
  create-service-identity --name aura-gateway --audience zpay \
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
     SERVICE_CLIENTS='[{"audience":"zpay","client_id":"aura-gateway","identity_id":"<UUID>"}]'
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
(or merge into the existing array; if an entry for aura-gateway was set
earlier with another audience, change its `audience` to `zpay`):

```
SERVICE_CLIENTS=[{"client_id":"aura-gateway","identity_id":"<UUID>","audience":"zpay"}]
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
`aura/aura-gateway-zauth-zpay-eng222` of cypher-asi/zpay; its `HANDOFF.md`
lists aura-gateway's env: `ZPAY_URL`, `ZAUTH_URL`, `ZAUTH_IDENTITY_ID`,
`ZAUTH_MACHINE_ID`, `ZAUTH_MACHINE_KEY`), not #zauth.

**Step D: check that zauth issues and introspects the token.** Run this
where the credential file is, before deleting it (step C):

```sh
cargo run -q -p zid-client -- --server https://zauth.zero.tech \
  service-token --audience zpay \
  --credential-file aura-gateway.credential > token.json
TOKEN=$(jq -r .access_token token.json)

# Claims: expect iss "https://zauth.zero.tech", aud ["zpay"],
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
`crates/zpay-service/src/settings.rs` and ships it. The UUID is not a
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
| `AURA_GATEWAY.identity_id` in zpay `crates/zpay-service/src/settings.rs` | After #zpay sets it | Anyone (public repo) |

If the step A output and the credential file are both lost before step B,
the UUID can't be recovered in any useful way. Run step A again; the old
identity can be disabled with `POST /v1/admin/identities/<uuid>/disable` if
its UUID is known.

## Who does what

| Step | Who |
|---|---|
| Land the zauth change, deploy it | Done by #zauth (zauth `main`, live) |
| A: `create-service-identity` | User (holds the secret); done, `c6f4fde9-84f5-43c0-8080-d3ea50806d9c` |
| B: set `SERVICE_CLIENTS` in Vercel, redeploy | User (Vercel production env) |
| C: aura-gateway secrets | User |
| D: token check | User (needs the credential) |
| Set `AURA_GATEWAY.identity_id` and audience `zpay` in zpay | Done by #zpay |

## Decisions

Made by COO9 (#zpay coordinator); change them in #zauth if needed.

- **Redeploy after `SERVICE_CLIENTS`.** If a #zauth member can rerun the
  "Vercel production" job, use that (step B). If none can, the user clicks
  Redeploy on the latest production deployment in Vercel after setting
  `SERVICE_CLIENTS`.
- **Looking up the identity.** zauth has no way to list identities or find
  one by name (section 6). The `identity_id:` line printed by
  `create-service-identity` is the only source of aura-gateway's UUID.
