# Hand-off: aura-gateway calls zpay with its own zauth token

This branch (`aura/aura-gateway-zauth-zpay-eng222` of cypher-asi/zpay) is
aura-gateway's tree, not zpay's. It replaces ENG201's
`aura/aura-gateway-zauth-handoff-eng201`, which used the old service name and
audience; don't use that one.

| Commit | What | Push to aura-gateway? |
|---|---|---|
| `feat(billing): call zpay with aura-gateway's own zauth token` (`HEAD~1`) | The change, on aura-gateway `main` (`ebf0f18`) | Yes |
| `Hand-off only: PR.md and HANDOFF.md ...` (`HEAD`) | `PR.md` (the PR body) and this file | **No** |

## 1. Push the branch and open the PR (user: needs write access to cypher-asi/aura-gateway)

```sh
git clone https://github.com/cypher-asi/aura-gateway.git
cd aura-gateway
git fetch https://github.com/cypher-asi/zpay.git aura/aura-gateway-zauth-zpay-eng222
git show FETCH_HEAD:PR.md > /tmp/aura-gateway-PR.md
git checkout -b zauth-billing-token FETCH_HEAD~1
git push -u origin zauth-billing-token
gh pr create -R cypher-asi/aura-gateway --base main --head zauth-billing-token \
  --title "feat(billing): call zpay with aura-gateway's own zauth token" \
  --body-file /tmp/aura-gateway-PR.md
```

If `zauth-billing-token` already exists on aura-gateway from the earlier
hand-off, replace it with `git push --force-with-lease -u origin zauth-billing-token`,
then update the PR text with
`gh pr edit zauth-billing-token -R cypher-asi/aura-gateway --title "feat(billing): call zpay with aura-gateway's own zauth token" --body-file /tmp/aura-gateway-PR.md`.
If aura-gateway `main` has moved past `ebf0f18`, run `git rebase origin/main`
before pushing.

## 2. Before merging: zauth and zpay

- **zauth** is done in zauth `main` (audience `zpay`, deployed). It issues
  aura-gateway tokens only once `SERVICE_CLIENTS` in the zauth Vercel
  project's Production env holds
  `[{"client_id":"aura-gateway","identity_id":"c6f4fde9-84f5-43c0-8080-d3ea50806d9c","audience":"zpay"}]`
  and zauth was redeployed. If an entry with the old audience was set
  earlier, change its `audience` to `zpay` and redeploy. zauth's own runbook
  is `docs/integration/service-token-setup.md` and
  `scripts/setup-aura-gateway-token.sh` in cypher-asi/zauth.
- **zpay** must accept the audience `zpay` (a #zpay change in zpay's
  settings). It already lets `c6f4fde9-84f5-43c0-8080-d3ea50806d9c` in.

Ship aura-gateway last. Until zpay accepts the token, every paid request
answers `503 BILLING_UNAVAILABLE`.

## 3. aura-gateway's env (user: its Vercel project, Production)

Set these **before** the deploy (values from `aura-gateway.credential`):

| Variable | Value |
|---|---|
| `ZPAY_URL` | `https://zpay.zero.tech` (new name of the billing URL setting; startup stops without it) |
| `ZAUTH_URL` | `https://zauth.zero.tech` |
| `ZAUTH_IDENTITY_ID` | `c6f4fde9-84f5-43c0-8080-d3ea50806d9c` |
| `ZAUTH_MACHINE_ID` | The `ZAUTH_MACHINE_ID=` line of the credential file |
| `ZAUTH_MACHINE_KEY` | **Secret.** The `ZAUTH_MACHINE_KEY=` line of the credential file |

`ZAUTH_AUDIENCE` is optional (default `zpay`).

With the Vercel CLI, from a checkout linked to aura-gateway's project:

```sh
printf '%s' https://zpay.zero.tech | vercel env add ZPAY_URL production
printf '%s' https://zauth.zero.tech | vercel env add ZAUTH_URL production
printf '%s' c6f4fde9-84f5-43c0-8080-d3ea50806d9c | vercel env add ZAUTH_IDENTITY_ID production
sed -n 's/^ZAUTH_MACHINE_ID=//p' ~/aura-gateway.credential | tr -d '\n' | vercel env add ZAUTH_MACHINE_ID production
sed -n 's/^ZAUTH_MACHINE_KEY=//p' ~/aura-gateway.credential | tr -d '\n' | vercel env add ZAUTH_MACHINE_KEY production --sensitive
```

Then merge the PR, which deploys it. Once it is live and a paid request goes
through, **delete** the two old variables; this change reads neither:

```sh
vercel env rm Z_BILLING_URL production --yes
vercel env rm Z_BILLING_API_KEY production --yes
```

Finally delete `~/aura-gateway.credential`.

## 4. Tests

On this branch, `cargo build --workspace --all-targets` and
`cargo test --workspace` pass (counts in `PR.md`, "Tests").
