# Hand-off: zauth service tokens and PKCE for zpay (audience `zpay`)

This branch (`aura/zauth-service-tokens-zpay-eng222` of cypher-asi/zpay) is
zauth's tree, not zpay's. It replaces ENG202's
`aura/zauth-service-tokens-handoff-eng202` (and ENG184's PKCE-only
`aura/zauth-oauth-pkce-handoff-eng184`), which used the old service name as
the token audience; don't use those.

## 1. Nothing to push: it is already in zauth `main`

#zauth landed this work in cypher-asi/zauth itself, with the audience
already renamed to `zpay`:

| zauth `main` commit | What |
|---|---|
| `b6b3166` | Sign in to zpay's operator console with zauth: authorization code + PKCE |
| `fca9c53`, `f5a2b98` | Service tokens: aura-gateway signs in with its machine key |
| `e6a4bef` | Rename the audience to `zpay` everywhere |
| `49c1ace`, `a76a182`, `ff8125d` | Runbook and `scripts/setup-aura-gateway-token.sh`; last old-name references removed |

Production (`https://zauth.zero.tech/health`) runs `83a136c`, which contains
all of the code above (checked 2026-12-13). zauth `main` (`7db2ff4`) has no
reference to the old name left.

So the user pushes nothing to zauth. The commits on this branch
(`Sign in to zpay's operator console ...`, `Service tokens: aura-gateway
signs in with its machine key for zpay`, then `PR.md` and this file) are the
old hand-off with the audience changed to `zpay`, kept only as a reference.
Their tests pass on this branch (section 3).

## 2. zauth env (user: zauth Vercel project, Production)

One variable, no old-name variable to delete:

```
SERVICE_CLIENTS=[{"client_id":"aura-gateway","identity_id":"c6f4fde9-84f5-43c0-8080-d3ea50806d9c","audience":"zpay"}]
```

- If `SERVICE_CLIENTS` is not set yet, add it with that value.
- If it was set earlier with the old audience, edit it so `audience` is
  `zpay`. An entry with the old audience gives aura-gateway tokens zpay
  refuses.
- Then redeploy zauth (Vercel: Redeploy on the latest production
  deployment), because env changes only reach new deployments.
- Keep `JWT_AUDIENCE` different from `zpay`, or zauth refuses to start.

CLI equivalent, from a checkout linked to the zauth Vercel project:

```sh
vercel env rm SERVICE_CLIENTS production --yes   # only if it already exists
printf '%s' '[{"client_id":"aura-gateway","identity_id":"c6f4fde9-84f5-43c0-8080-d3ea50806d9c","audience":"zpay"}]' \
  | vercel env add SERVICE_CLIENTS production
```

Check it, where `aura-gateway.credential` is (zauth checkout at `main`):

```sh
cargo run -q -p zid-client -- --server https://zauth.zero.tech \
  service-token --audience zpay --credential-file ~/aura-gateway.credential \
  | jq -r .access_token | cut -d. -f2 | base64 -d 2>/dev/null; echo
```

Expect `"aud":["zpay"]`, `"iss":"https://zauth.zero.tech"` and
`"sub":"c6f4fde9-84f5-43c0-8080-d3ea50806d9c"`. Or run zauth's
`./scripts/setup-aura-gateway-token.sh`, which does the same and asks zpay
whether it accepts the token.

zpay must accept the audience `zpay` (a #zpay change); aura-gateway's side is
`aura/aura-gateway-zauth-zpay-eng222` of cypher-asi/zpay (its `HANDOFF.md`).

## 3. Tests run on this branch

- `cargo test --locked -p zid-sessions -p zid-client -p zid-server -p zid-storage`:
  357 passed.
- `cargo test --locked -p zid-integration-tests --test service_tokens --test oauth_authorize --test stored_types`
  (Postgres in Docker): 29 passed.
