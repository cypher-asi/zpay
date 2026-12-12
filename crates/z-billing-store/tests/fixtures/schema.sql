-- The tables, functions and seed rows zpay's store code expects, in one file,
-- for tests on a disposable PostgreSQL server only.
--
-- zpay has no database migrations: the user chose to remove them for now
-- (docs/configuration.md, Decisions). Nothing applies this file outside
-- tests, and production gets no zpay tables from zpay. Tests load it into a
-- fresh database with `#[sqlx::test(migrations = false, fixtures(...))]` or
-- `sqlx::raw_sql(include_str!(...))`. It is the SQL of the former
-- migrations 0001 to 0018, in their order, so tests see the schema they saw
-- before. When the store code needs a new table or column, add it here.

-- ---- create accounts ----

-- Billing accounts
CREATE TABLE accounts (
    user_id UUID PRIMARY KEY,
    balance_cents BIGINT NOT NULL DEFAULT 0,
    lifetime_purchased_cents BIGINT NOT NULL DEFAULT 0,
    lifetime_granted_cents BIGINT NOT NULL DEFAULT 0,
    lifetime_used_cents BIGINT NOT NULL DEFAULT 0,
    subscription JSONB,
    auto_refill JSONB,
    lago_customer_id TEXT,
    stripe_customer_id TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Credit transactions (ULID-ordered)
CREATE TABLE credit_transactions (
    id TEXT PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES accounts(user_id),
    amount_cents BIGINT NOT NULL,
    transaction_type TEXT NOT NULL,
    balance_after_cents BIGINT NOT NULL,
    description TEXT NOT NULL,
    metadata JSONB NOT NULL DEFAULT '{}',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_credit_transactions_user_id ON credit_transactions(user_id, created_at DESC);

-- Usage events (for idempotency)
CREATE TABLE usage_events (
    event_id TEXT PRIMARY KEY,
    user_id UUID NOT NULL,
    agent_id UUID,
    source JSONB NOT NULL,
    metric JSONB NOT NULL,
    quantity DOUBLE PRECISION NOT NULL,
    cost_cents BIGINT NOT NULL,
    event_timestamp TIMESTAMPTZ NOT NULL,
    metadata JSONB NOT NULL DEFAULT '{}',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_usage_events_user_id ON usage_events(user_id, event_timestamp DESC);

-- ---- create processed webhooks ----

-- Processed webhook events for idempotency / replay protection
CREATE TABLE processed_webhooks (
    event_id TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    processed_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- ---- add grant timestamps ----

-- Add columns for credit grant tracking and ZERO Pro status.

ALTER TABLE accounts ADD COLUMN is_zero_pro BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE accounts ADD COLUMN signup_grant_at TIMESTAMPTZ;
ALTER TABLE accounts ADD COLUMN last_daily_grant_at TIMESTAMPTZ;
ALTER TABLE accounts ADD COLUMN last_monthly_grant_at TIMESTAMPTZ;

-- ---- add referred by ----

-- Track who referred this user for deferred referral credits.
-- Populated during signup grant, consumed when user subscribes to a paid plan.

ALTER TABLE accounts ADD COLUMN referred_by TEXT;

-- ---- compat credit ledger ----

-- Each hosted checkout has an immutable local quote. A Stripe event is proof
-- of payment, never the source of the credit quantity or beneficiary.
CREATE TABLE compat_credit_checkouts (
    session_id TEXT PRIMARY KEY CHECK (session_id <> ''),
    owner_id TEXT NOT NULL CHECK (owner_id <> ''),
    credit_units BIGINT NOT NULL CHECK (credit_units > 0),
    amount_minor BIGINT NOT NULL CHECK (amount_minor > 0),
    currency TEXT NOT NULL CHECK (currency ~ '^[a-z]{3}$'),
    UNIQUE (session_id, owner_id, credit_units)
);

-- The fulfillment record IS the credit: there is no second mutable balance
-- or processed flag that could get out of sync with the ledger.
CREATE TABLE compat_credit_ledger (
    entry_id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    owner_id TEXT NOT NULL CHECK (owner_id <> ''),
    credit_units BIGINT NOT NULL CHECK (credit_units <> 0),
    session_id TEXT UNIQUE,
    payment_intent TEXT UNIQUE CHECK (payment_intent <> ''),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((session_id IS NULL) = (payment_intent IS NULL)),
    FOREIGN KEY (session_id, owner_id, credit_units)
        REFERENCES compat_credit_checkouts (session_id, owner_id, credit_units)
);
CREATE INDEX compat_credit_ledger_owner_entries ON compat_credit_ledger (owner_id, entry_id DESC);

CREATE FUNCTION compat_reject_credit_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'credit records are append-only';
END;
$$;
CREATE TRIGGER compat_credit_ledger_immutable BEFORE UPDATE OR DELETE OR TRUNCATE
    ON compat_credit_ledger FOR EACH STATEMENT EXECUTE FUNCTION compat_reject_credit_mutation();
CREATE TRIGGER compat_credit_checkout_immutable BEFORE UPDATE OR DELETE OR TRUNCATE
    ON compat_credit_checkouts FOR EACH STATEMENT EXECUTE FUNCTION compat_reject_credit_mutation();

-- ---- compat customers ----

-- Legacy ZERO identities are strings, not necessarily native account UUIDs.
-- Never join identities using an email address supplied by the caller.
CREATE TABLE compat_customers (
    zero_user_id TEXT PRIMARY KEY CHECK (zero_user_id <> ''),
    stripe_customer_id TEXT NOT NULL UNIQUE CHECK (stripe_customer_id <> '')
);

-- ---- compat subscriptions ----

CREATE TABLE compat_subscriptions (
    zero_user_id TEXT NOT NULL REFERENCES compat_customers(zero_user_id),
    type TEXT NOT NULL CHECK (type IN ('ZERO','WILDER')),
    status TEXT,
    stripe_subscription_id TEXT UNIQUE,
    subscribed_at TIMESTAMPTZ,
    first_subscribed_at TIMESTAMPTZ,
    current_period_end TIMESTAMPTZ,
    cancelled_at TIMESTAMPTZ,
    latest_payment_intent_id TEXT,
    -- Commit the create operation before contacting Stripe, even if the worker dies.
    operation_id UUID NOT NULL DEFAULT gen_random_uuid(),
    operation_started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    cancel_completed BOOLEAN NOT NULL DEFAULT false,
    PRIMARY KEY (zero_user_id, type)
);

-- ---- compat debits ----

CREATE TABLE compat_debits (
    transaction_id UUID PRIMARY KEY,
    owner_id TEXT NOT NULL CHECK (owner_id <> ''),
    amount BIGINT NOT NULL CHECK (amount BETWEEN 1 AND 100000000),
    reason TEXT NOT NULL CHECK (reason <> ''),
    reference_id TEXT,
    metadata JSONB CHECK (jsonb_typeof(metadata) = 'object'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (owner_id, reference_id)
);

CREATE TRIGGER compat_debits_immutable BEFORE UPDATE OR DELETE OR TRUNCATE
    ON compat_debits FOR EACH STATEMENT EXECUTE FUNCTION compat_reject_credit_mutation();

-- ---- compat credit checkout details ----

-- Extend the append-only quote in place; do not rewrite old receipts or
-- infer a Stripe customer for purchases created before customer binding.
ALTER TABLE compat_credit_checkouts
    ADD COLUMN purchase_id UUID NOT NULL DEFAULT gen_random_uuid() UNIQUE,
    ADD COLUMN tier_id TEXT NOT NULL DEFAULT 'legacy' CHECK (tier_id <> ''),
    ADD COLUMN stripe_customer_id TEXT CHECK (stripe_customer_id <> ''),
    ADD COLUMN created_at TIMESTAMPTZ NOT NULL DEFAULT now();

CREATE INDEX compat_credit_checkouts_owner ON compat_credit_checkouts (owner_id);

-- ---- compat orders ----

-- Append the defaulted column so legacy two-value INSERTs remain valid.
ALTER TABLE compat_customers
    ADD COLUMN billing_id UUID NOT NULL DEFAULT gen_random_uuid() UNIQUE;

CREATE TABLE compat_orders (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES compat_customers(billing_id),
    product TEXT NOT NULL CHECK (product IN ('vehicle', 'pack', 'store')),
    stripe_payment_intent_id TEXT NOT NULL UNIQUE CHECK (stripe_payment_intent_id <> ''),
    amount_cents BIGINT NOT NULL CHECK (amount_cents >= 0),
    wallet_address TEXT NOT NULL CHECK (wallet_address <> ''),
    status TEXT NOT NULL CHECK (status IN ('paid', 'undelivered', 'delivered', 'refund_failed', 'refunded')),
    transaction_hash TEXT,
    details JSONB CHECK (jsonb_typeof(details) = 'object'),
    error_code VARCHAR(50),
    error_message TEXT,
    delivered_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX compat_orders_user_created ON compat_orders(user_id, created_at DESC, id DESC);
CREATE INDEX compat_orders_wallet_created ON compat_orders(wallet_address, created_at DESC, id DESC);
CREATE INDEX compat_orders_status_created ON compat_orders(status, created_at DESC, id DESC);

-- ---- wilder autobuys ----

-- A WILD-only billing user need not have a Stripe customer.
ALTER TABLE compat_customers ALTER COLUMN stripe_customer_id DROP NOT NULL;

CREATE TABLE wilder_packs_autobuys (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    zero_user_id text NOT NULL CHECK (zero_user_id <> ''),
    wallet_address text NOT NULL,
    payment_type text NOT NULL CHECK (payment_type IN ('card','wild')),
    email text,
    stripe_customer_id text,
    payment_method_id text,
    budget_usd_cents bigint CHECK (budget_usd_cents >= 100),
    packs_per_period integer CHECK (packs_per_period BETWEEN 1 AND 10),
    CHECK (CASE WHEN payment_type = 'card' THEN
        email IS NOT NULL AND stripe_customer_id IS NOT NULL AND payment_method_id IS NOT NULL AND budget_usd_cents IS NOT NULL AND packs_per_period IS NULL
        ELSE email IS NULL AND stripe_customer_id IS NULL AND payment_method_id IS NULL AND budget_usd_cents IS NULL AND packs_per_period IS NOT NULL END),
    frequency text NOT NULL CHECK (frequency IN ('daily','weekly','monthly')),
    status text NOT NULL DEFAULT 'active' CHECK (status IN ('active','paused','failed','cancelled')),
    next_run_at timestamptz NOT NULL,
    last_run_at timestamptz,
    total_packs_purchased bigint NOT NULL DEFAULT 0,
    total_usd_spent_cents bigint NOT NULL DEFAULT 0,
    consecutive_failures integer NOT NULL DEFAULT 0,
    retry_count integer NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    paused_at timestamptz,
    cancelled_at timestamptz
);
CREATE UNIQUE INDEX wilder_autobuy_one_live_owner ON wilder_packs_autobuys(zero_user_id) WHERE status IN ('active','paused');
CREATE INDEX wilder_autobuy_due ON wilder_packs_autobuys(next_run_at) WHERE status = 'active';

CREATE TABLE wilder_packs_autobuy_runs (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    autobuy_id uuid NOT NULL REFERENCES wilder_packs_autobuys(id),
    status text NOT NULL,
    wild_price_usd text,
    packs_requested integer,
    packs_purchased integer,
    amount_charged_cents bigint,
    stripe_payment_intent_id text,
    blockchain_tx_hash text,
    error_code text,
    error_message text,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX wilder_autobuy_history ON wilder_packs_autobuy_runs(autobuy_id,created_at DESC,id DESC);

-- ---- scheduler ----

-- A claim is a durable fence, not an expiring lease. After a crash an operator
-- must reconcile the external effect before completing the claim.
CREATE TABLE wilder_autobuy_scheduler_claims (
    idempotency_key text PRIMARY KEY,
    autobuy_id uuid NOT NULL REFERENCES wilder_packs_autobuys(id),
    advanced_run_at timestamptz NOT NULL,
    claimed_at timestamptz NOT NULL DEFAULT now(),
    completed_at timestamptz
);
CREATE UNIQUE INDEX wilder_autobuy_one_inflight
    ON wilder_autobuy_scheduler_claims(autobuy_id) WHERE completed_at IS NULL;

-- ---- compat subscription status ----

ALTER TABLE compat_subscriptions
    ADD COLUMN id UUID NOT NULL DEFAULT gen_random_uuid() UNIQUE,
    ADD COLUMN created_at TIMESTAMPTZ,
    ADD COLUMN updated_at TIMESTAMPTZ;

-- Legacy rows have no audit clock. Approximate creation from first/current
-- subscription start, falling back to the stored operation start. Approximate
-- the last write from the latest known event (not a future period end).
UPDATE compat_subscriptions SET
    created_at = coalesce(first_subscribed_at, subscribed_at, operation_started_at),
    updated_at = greatest(first_subscribed_at, subscribed_at, cancelled_at, operation_started_at);

ALTER TABLE compat_subscriptions
    ALTER COLUMN created_at SET NOT NULL,
    ALTER COLUMN created_at SET DEFAULT now(),
    ALTER COLUMN updated_at SET NOT NULL,
    ALTER COLUMN updated_at SET DEFAULT now();

CREATE FUNCTION compat_subscription_touch() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.updated_at := clock_timestamp();
    RETURN NEW;
END;
$$;

CREATE TRIGGER compat_subscription_updated BEFORE UPDATE ON compat_subscriptions
    FOR EACH ROW EXECUTE FUNCTION compat_subscription_touch();

-- ---- wilder wild spent ----

-- Private run accounting. Deliberately excluded from the history wire response.
ALTER TABLE wilder_packs_autobuy_runs ADD COLUMN wild_spent numeric(18,2);

-- ---- stripe test mode ----

-- Stripe test mode for the operator console (docs/operator-stripe-modes.md).
-- Records from the optional separate Stripe test account live only here,
-- tagged with Stripe's `livemode`, which must be false. Live billing tables
-- (accounts, credit_transactions, processed_webhooks, compat_*) never hold
-- test-mode data, and no live code or report reads these tables.
CREATE TABLE stripe_test_events (
    event_id TEXT PRIMARY KEY CHECK (event_id <> ''),
    livemode BOOLEAN NOT NULL DEFAULT false CHECK (NOT livemode),
    event_type TEXT NOT NULL CHECK (event_type <> ''),
    zero_user_id TEXT,
    stripe_customer_id TEXT,
    object_type TEXT,
    object_id TEXT,
    amount_cents BIGINT,
    currency TEXT,
    stripe_created_at TIMESTAMPTZ,
    received_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX stripe_test_events_user ON stripe_test_events (zero_user_id, received_at DESC);
CREATE INDEX stripe_test_events_customer ON stripe_test_events (stripe_customer_id, received_at DESC);

-- The test account's customer for each holder. Never copied to accounts.
CREATE TABLE stripe_test_customers (
    zero_user_id TEXT PRIMARY KEY CHECK (zero_user_id <> ''),
    stripe_customer_id TEXT NOT NULL CHECK (stripe_customer_id <> ''),
    livemode BOOLEAN NOT NULL DEFAULT false CHECK (NOT livemode),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- ---- billing catalog ----

-- Billing catalog: projects, products and product types (docs/billing-catalog.md).
--
-- Additive only. This migration creates new tables and seeds them; it does not
-- alter, rewrite, lock or add triggers to any existing table, and nothing that
-- existed before reads these tables. Existing billing records are tied to
-- products through billing_product_links, keyed by the discriminator each
-- record already carries (a plan name, a transaction type, an order product).

-- Product types are rows, not a Postgres enum or CHECK list: a new type is one
-- INSERT (or the operator endpoint), never a schema change.
CREATE TABLE billing_product_types (
    key TEXT PRIMARY KEY CHECK (key ~ '^[a-z][a-z0-9_]{0,63}$'),
    name TEXT NOT NULL CHECK (name <> ''),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE billing_projects (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    slug TEXT NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND length(slug) <= 64),
    name TEXT NOT NULL CHECK (name <> ''),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Product slugs are unique across projects, so a product is addressed by its
-- slug alone.
CREATE TABLE billing_products (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id UUID NOT NULL REFERENCES billing_projects(id),
    slug TEXT NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND length(slug) <= 64),
    name TEXT NOT NULL CHECK (name <> ''),
    product_type TEXT NOT NULL REFERENCES billing_product_types(key),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX billing_products_project ON billing_products (project_id, slug);

-- One record kind and discriminator value belongs to at most one product.
-- `source` names where the record lives and `key` the value that selects it;
-- see docs/billing-catalog.md for the full table. Adding a source needs code
-- that reads it, so the list is a CHECK.
CREATE TABLE billing_product_links (
    source TEXT NOT NULL CHECK (source IN (
        'stripe_price_env',          -- key: env var name, e.g. STRIPE_PRICE_PRO
        'stripe_price',              -- key: Stripe price id, e.g. price_123
        'native_subscription_plan',  -- key: accounts.subscription->>'plan'
        'native_credit_transaction', -- key: credit_transactions.transaction_type
        'compat_subscription_type',  -- key: compat_subscriptions.type
        'compat_credit_checkout',    -- key: 'all'
        'compat_order_product',      -- key: compat_orders.product
        'wilder_autobuy'             -- key: 'all'
    )),
    key TEXT NOT NULL CHECK (key <> '' AND length(key) <= 255),
    product_id UUID NOT NULL REFERENCES billing_products(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (source, key)
);
CREATE INDEX billing_product_links_product ON billing_product_links (product_id);

-- Seeds. ON CONFLICT keeps the migration safe on a database where an operator
-- already created any of these rows by hand.
INSERT INTO billing_product_types (key, name) VALUES
    ('one_time', 'One-time purchase'),
    ('subscription', 'Subscription'),
    ('auto_buy', 'Auto-buy')
ON CONFLICT (key) DO NOTHING;

INSERT INTO billing_projects (slug, name) VALUES
    ('zero', 'ZERO'),
    ('wilder-world', 'Wilder World')
ON CONFLICT (slug) DO NOTHING;

INSERT INTO billing_products (project_id, slug, name, product_type)
SELECT p.id, v.slug, v.name, v.product_type
FROM (VALUES
    ('zero', 'zero-pro', 'ZERO Pro', 'subscription'),
    ('zero', 'zero-credits', 'ZERO Credits', 'one_time'),
    ('wilder-world', 'wilder-packs', 'Wilder Packs', 'one_time'),
    ('wilder-world', 'wilder-packs-autobuy', 'Wilder Packs Auto-buy', 'auto_buy')
) AS v (project, slug, name, product_type)
JOIN billing_projects p ON p.slug = v.project
ON CONFLICT (slug) DO NOTHING;

INSERT INTO billing_product_links (source, key, product_id)
SELECT v.source, v.key, p.id
FROM (VALUES
    ('stripe_price_env', 'STRIPE_PRICE_PRO', 'zero-pro'),
    ('native_subscription_plan', 'pro', 'zero-pro'),
    ('native_subscription_plan', 'standard', 'zero-pro'),
    ('compat_subscription_type', 'ZERO', 'zero-pro'),
    ('native_credit_transaction', 'purchase', 'zero-credits'),
    ('native_credit_transaction', 'auto_refill', 'zero-credits'),
    ('compat_credit_checkout', 'all', 'zero-credits'),
    ('compat_order_product', 'pack', 'wilder-packs'),
    ('wilder_autobuy', 'all', 'wilder-packs-autobuy')
) AS v (source, key, product)
JOIN billing_products p ON p.slug = v.product
ON CONFLICT (source, key) DO NOTHING;
