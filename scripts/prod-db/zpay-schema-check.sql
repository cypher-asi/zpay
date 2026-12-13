-- Read-only checks of schema `zpay` in production's `neondb`.
-- Run: psql "$DATABASE_URL" -X -v ON_ERROR_STOP=1 -f zpay-schema-check.sql
-- Everything runs in a READ ONLY transaction and ends in ROLLBACK; it reads
-- counts and timestamps only, never row contents of traffic tables.

BEGIN TRANSACTION READ ONLY;

-- 1. Right database, and the schema exists.
--    Expect: neondb, and one row for zpay.
SELECT current_database() AS database, current_user AS role, now() AS checked_at;
SELECT nspname AS schema, pg_get_userbyid(nspowner) AS owner
FROM pg_namespace WHERE nspname = 'zpay';

-- 2. Row count of every table in zpay.
--    Seed-only means: billing_product_types 3, billing_projects 2,
--    billing_products 4, billing_product_links 9, _sqlx_migrations 18,
--    and every other table 0.
SELECT c.relname AS table_name,
       (xpath('/row/n/text()',
              query_to_xml(format('SELECT count(*) AS n FROM zpay.%I', c.relname),
                           false, true, '')))[1]::text::bigint AS row_count
FROM pg_class c
WHERE c.relnamespace = 'zpay'::regnamespace AND c.relkind IN ('r', 'p')
ORDER BY 1;

-- 3. The four catalog tables hold exactly the seed rows of the old
--    migration 0018 (crates/z-billing-store/tests/fixtures/schema.sql).
--    Expect: rows 3/2/4/9, non_seed_rows 0, distinct_created_at 1.
SELECT 'billing_product_types' AS table_name, count(*) AS rows,
       count(*) FILTER (WHERE (key, name) NOT IN (VALUES
           ('one_time', 'One-time purchase'), ('subscription', 'Subscription'),
           ('auto_buy', 'Auto-buy'))) AS non_seed_rows,
       count(DISTINCT created_at) AS distinct_created_at,
       min(created_at) AS earliest, max(created_at) AS latest
FROM zpay.billing_product_types
UNION ALL
SELECT 'billing_projects', count(*),
       count(*) FILTER (WHERE (slug, name, status) NOT IN (VALUES
           ('zero', 'ZERO', 'active'), ('wilder-world', 'Wilder World', 'active'))
           OR updated_at <> created_at),
       count(DISTINCT created_at), min(created_at), max(created_at)
FROM zpay.billing_projects
UNION ALL
SELECT 'billing_products', count(*),
       count(*) FILTER (WHERE (pj.slug, p.slug, p.name, p.product_type, p.status) NOT IN (VALUES
           ('zero', 'zero-pro', 'ZERO Pro', 'subscription', 'active'),
           ('zero', 'zero-credits', 'ZERO Credits', 'one_time', 'active'),
           ('wilder-world', 'wilder-packs', 'Wilder Packs', 'one_time', 'active'),
           ('wilder-world', 'wilder-packs-autobuy', 'Wilder Packs Auto-buy', 'auto_buy', 'active'))
           OR p.updated_at <> p.created_at),
       count(DISTINCT p.created_at), min(p.created_at), max(p.created_at)
FROM zpay.billing_products p JOIN zpay.billing_projects pj ON pj.id = p.project_id
UNION ALL
SELECT 'billing_product_links', count(*),
       count(*) FILTER (WHERE (l.source, l.key, p.slug) NOT IN (VALUES
           ('stripe_price_env', 'STRIPE_PRICE_PRO', 'zero-pro'),
           ('native_subscription_plan', 'pro', 'zero-pro'),
           ('native_subscription_plan', 'standard', 'zero-pro'),
           ('compat_subscription_type', 'ZERO', 'zero-pro'),
           ('native_credit_transaction', 'purchase', 'zero-credits'),
           ('native_credit_transaction', 'auto_refill', 'zero-credits'),
           ('compat_credit_checkout', 'all', 'zero-credits'),
           ('compat_order_product', 'pack', 'wilder-packs'),
           ('wilder_autobuy', 'all', 'wilder-packs-autobuy'))),
       count(DISTINCT l.created_at), min(l.created_at), max(l.created_at)
FROM zpay.billing_product_links l JOIN zpay.billing_products p ON p.id = l.product_id;

-- 4. Migration history. Expect: 18 rows, versions 1 to 18, all successful,
--    installed during PR #82's release.
SELECT count(*) AS migrations, min(version) AS first, max(version) AS last,
       bool_and(success) AS all_succeeded,
       min(installed_on) AS installed_from, max(installed_on) AS installed_to
FROM zpay._sqlx_migrations;

-- 5. Time range of every non-empty timestamp column in zpay (earliest and
--    latest value only). Seed-only means: only _sqlx_migrations and the four
--    billing_* tables appear. Any other table here is real traffic, with its
--    time range.
SELECT * FROM (
SELECT c.relname AS table_name, a.attname AS column_name,
       (xpath('/row/lo/text()', x))[1]::text AS earliest,
       (xpath('/row/hi/text()', x))[1]::text AS latest
FROM pg_class c
JOIN pg_attribute a ON a.attrelid = c.oid
CROSS JOIN LATERAL query_to_xml(
    format('SELECT min(%1$I) AS lo, max(%1$I) AS hi FROM zpay.%2$I', a.attname, c.relname),
    false, true, '') AS x
WHERE c.relnamespace = 'zpay'::regnamespace AND c.relkind IN ('r', 'p')
  AND a.attnum > 0 AND NOT a.attisdropped AND a.atttypid = 'timestamptz'::regtype
) ranges
WHERE earliest IS NOT NULL
ORDER BY 1, 2;

-- 6. Nothing outside zpay depends on an object inside it (a view, foreign
--    key, trigger, default or column type in public or elsewhere).
--    Expect: no rows.
SELECT pg_describe_object(d.classid, d.objid, d.objsubid) AS dependent_object,
       pg_describe_object(d.refclassid, d.refobjid, d.refobjsubid) AS depends_on
FROM pg_depend d
CROSS JOIN LATERAL pg_identify_object(d.refclassid, d.refobjid, d.refobjsubid) AS ref
CROSS JOIN LATERAL pg_identify_object(d.classid, d.objid, d.objsubid) AS dep
WHERE (ref.schema = 'zpay' OR (d.refclassid = 'pg_namespace'::regclass
                               AND d.refobjid = 'zpay'::regnamespace))
  AND dep.schema IS DISTINCT FROM 'zpay'
  AND d.classid NOT IN ('pg_trigger'::regclass, 'pg_attrdef'::regclass,
                        'pg_rewrite'::regclass, 'pg_constraint'::regclass,
                        'pg_policy'::regclass)
  AND d.deptype IN ('n', 'a')
UNION ALL
-- triggers, defaults, rules, constraints and policies carry no schema of
-- their own; they belong to the schema of their table
SELECT pg_describe_object(d.classid, d.objid, d.objsubid),
       pg_describe_object(d.refclassid, d.refobjid, d.refobjsubid)
FROM pg_depend d
CROSS JOIN LATERAL pg_identify_object(d.refclassid, d.refobjid, d.refobjsubid) AS ref
JOIN LATERAL (
    SELECT tgrelid AS rel FROM pg_trigger WHERE d.classid = 'pg_trigger'::regclass AND oid = d.objid
    UNION ALL SELECT adrelid FROM pg_attrdef WHERE d.classid = 'pg_attrdef'::regclass AND oid = d.objid
    UNION ALL SELECT ev_class FROM pg_rewrite WHERE d.classid = 'pg_rewrite'::regclass AND oid = d.objid
    UNION ALL SELECT conrelid FROM pg_constraint WHERE d.classid = 'pg_constraint'::regclass AND oid = d.objid
    UNION ALL SELECT polrelid FROM pg_policy WHERE d.classid = 'pg_policy'::regclass AND oid = d.objid
) owner_rel ON true
JOIN pg_class oc ON oc.oid = owner_rel.rel
WHERE ref.schema = 'zpay'
  AND oc.relnamespace <> 'zpay'::regnamespace
  AND d.deptype IN ('n', 'a');

-- 7. What public holds now, to compare after the drop. Counts only.
SELECT relkind, count(*) AS objects
FROM pg_class WHERE relnamespace = 'public'::regnamespace
GROUP BY 1 ORDER BY 1;

ROLLBACK;
