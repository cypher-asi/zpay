-- Drop schema `zpay` from production's `neondb`, only if it holds nothing but
-- the seed rows of the old migrations and nothing outside it depends on it.
-- Run: psql "$DATABASE_URL" -X -v ON_ERROR_STOP=1 -f zpay-schema-drop.sql
-- Any failed guard raises an error and the whole transaction rolls back, so
-- the schema stays exactly as it was.

BEGIN;
SET LOCAL lock_timeout = '5s';

DO $$
DECLARE
    -- Seed-only row counts; every table not listed must be empty.
    expected CONSTANT jsonb := '{"_sqlx_migrations": 18, "billing_product_types": 3,
        "billing_projects": 2, "billing_products": 4, "billing_product_links": 9}';
    tbl text;
    actual bigint;
    want bigint;
    outside_before bigint[];
    outside_after bigint[];
BEGIN
    IF current_database() <> 'neondb' THEN
        RAISE EXCEPTION 'connected to database %, expected neondb', current_database();
    END IF;

    -- Guard 1: no table in zpay holds rows beyond the seed counts.
    FOR tbl IN SELECT relname FROM pg_class
               WHERE relnamespace = 'zpay'::regnamespace AND relkind IN ('r', 'p')
    LOOP
        EXECUTE format('SELECT count(*) FROM zpay.%I', tbl) INTO actual;
        want := coalesce((expected ->> tbl)::bigint, 0);
        IF actual <> want THEN
            RAISE EXCEPTION 'zpay.% has % rows, seed-only is %; not dropping', tbl, actual, want;
        END IF;
    END LOOP;

    -- Guard 2: the catalog rows are the seed rows themselves.
    IF EXISTS (SELECT 1 FROM zpay.billing_product_types WHERE (key, name) NOT IN (VALUES
                   ('one_time', 'One-time purchase'), ('subscription', 'Subscription'),
                   ('auto_buy', 'Auto-buy')))
       OR EXISTS (SELECT 1 FROM zpay.billing_projects WHERE (slug, name) NOT IN (VALUES
                   ('zero', 'ZERO'), ('wilder-world', 'Wilder World')))
       OR EXISTS (SELECT 1 FROM zpay.billing_products WHERE (slug, name, product_type) NOT IN (VALUES
                   ('zero-pro', 'ZERO Pro', 'subscription'),
                   ('zero-credits', 'ZERO Credits', 'one_time'),
                   ('wilder-packs', 'Wilder Packs', 'one_time'),
                   ('wilder-packs-autobuy', 'Wilder Packs Auto-buy', 'auto_buy')))
       OR EXISTS (SELECT 1 FROM zpay.billing_product_links WHERE (source, key) NOT IN (VALUES
                   ('stripe_price_env', 'STRIPE_PRICE_PRO'),
                   ('native_subscription_plan', 'pro'),
                   ('native_subscription_plan', 'standard'),
                   ('compat_subscription_type', 'ZERO'),
                   ('native_credit_transaction', 'purchase'),
                   ('native_credit_transaction', 'auto_refill'),
                   ('compat_credit_checkout', 'all'),
                   ('compat_order_product', 'pack'),
                   ('wilder_autobuy', 'all')))
    THEN
        RAISE EXCEPTION 'zpay catalog tables differ from the seed rows; not dropping';
    END IF;

    -- Guard 3: the drop removes nothing outside zpay. Count every relation,
    -- function, type, constraint, trigger and default outside zpay (toast and
    -- temp schemas aside, which belong to their parent tables) before and after.
    SELECT ARRAY[
        (SELECT count(*) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname <> 'zpay' AND n.nspname !~ '^pg_(toast|temp)'),
        (SELECT count(*) FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname <> 'zpay'),
        (SELECT count(*) FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace
         WHERE n.nspname <> 'zpay' AND n.nspname !~ '^pg_(toast|temp)'),
        (SELECT count(*) FROM pg_constraint k JOIN pg_namespace n ON n.oid = k.connamespace
         WHERE n.nspname <> 'zpay'),
        (SELECT count(*) FROM pg_trigger g JOIN pg_class c ON c.oid = g.tgrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname <> 'zpay'),
        (SELECT count(*) FROM pg_attrdef d JOIN pg_class c ON c.oid = d.adrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname <> 'zpay'),
        (SELECT count(*) FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname <> 'zpay' AND n.nspname !~ '^pg_(toast|temp)' AND NOT a.attisdropped)
    ] INTO outside_before;

    EXECUTE 'DROP SCHEMA zpay CASCADE';

    SELECT ARRAY[
        (SELECT count(*) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname <> 'zpay' AND n.nspname !~ '^pg_(toast|temp)'),
        (SELECT count(*) FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
         WHERE n.nspname <> 'zpay'),
        (SELECT count(*) FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace
         WHERE n.nspname <> 'zpay' AND n.nspname !~ '^pg_(toast|temp)'),
        (SELECT count(*) FROM pg_constraint k JOIN pg_namespace n ON n.oid = k.connamespace
         WHERE n.nspname <> 'zpay'),
        (SELECT count(*) FROM pg_trigger g JOIN pg_class c ON c.oid = g.tgrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname <> 'zpay'),
        (SELECT count(*) FROM pg_attrdef d JOIN pg_class c ON c.oid = d.adrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname <> 'zpay'),
        (SELECT count(*) FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname <> 'zpay' AND n.nspname !~ '^pg_(toast|temp)' AND NOT a.attisdropped)
    ] INTO outside_after;

    IF outside_after IS DISTINCT FROM outside_before THEN
        RAISE EXCEPTION 'drop would change objects outside zpay (before %, after %); rolled back',
            outside_before, outside_after;
    END IF;

    RAISE NOTICE 'schema zpay dropped; objects outside it unchanged %', outside_after;
END
$$;

COMMIT;

-- Verify. Expect: zpay_schemas 0, and public's counts equal step 7 of the check.
SELECT count(*) AS zpay_schemas FROM pg_namespace WHERE nspname = 'zpay';
SELECT relkind, count(*) AS objects
FROM pg_class WHERE relnamespace = 'public'::regnamespace
GROUP BY 1 ORDER BY 1;
