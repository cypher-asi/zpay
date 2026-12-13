//! How zpay reaches its tables in PostgreSQL.
//!
//! Production's database (`neondb`, from Vercel's Neon integration) is shared
//! with other software, and zpay's tables live in their own schema there:
//! schema `zpay`, created by PR #82's release from the migrations that
//! `tests/fixtures/schema.sql` holds. zpay runs no migrations
//! (docs/configuration.md, Decisions).
//!
//! [`connect_options`] opens every connection with `search_path` set to that
//! schema in the startup packet, so zpay's unqualified table names resolve
//! there and nowhere else. Neon's pooler (`PgBouncer` in transaction mode)
//! refuses a `search_path` startup option, so a Neon pooled host
//! (`ep-…-pooler.<region>.aws.neon.tech`) is replaced by its direct host,
//! which takes the same credentials.
//!
//! [`check_schema`] tells, once at startup, whether the connection really
//! finds zpay's tables, and if not, what is missing in plain words.

use sqlx::postgres::PgConnectOptions;
use sqlx::PgPool;

/// The tables zpay's code reads and writes, as `tests/fixtures/schema.sql`
/// creates them.
pub const TABLES: &[&str] = &[
    "accounts",
    "credit_transactions",
    "usage_events",
    "processed_webhooks",
    "compat_credit_checkouts",
    "compat_credit_ledger",
    "compat_customers",
    "compat_subscriptions",
    "compat_debits",
    "compat_orders",
    "wilder_packs_autobuys",
    "wilder_packs_autobuy_runs",
    "wilder_autobuy_scheduler_claims",
    "stripe_test_events",
    "stripe_test_customers",
    "billing_product_types",
    "billing_projects",
    "billing_products",
    "billing_product_links",
];

/// The database URL could not be parsed. The message never quotes the URL.
#[derive(Debug, thiserror::Error)]
#[error("DATABASE_URL is not a valid PostgreSQL URL ({reason})")]
pub struct InvalidUrl {
    reason: String,
}

/// Why zpay would not find its tables through a connection.
#[derive(Debug, thiserror::Error)]
pub enum SchemaProblem {
    /// The check itself failed.
    #[error("could not check schema {schema}: {source}")]
    Database {
        /// The schema being checked.
        schema: String,
        /// What went wrong.
        #[source]
        source: sqlx::Error,
    },
    /// The server did not apply the `search_path` startup option.
    #[error("the session's search_path is {found:?}, not {schema}: the server ignored the startup option, so zpay's queries would not find its tables")]
    SearchPath {
        /// The schema zpay asked for.
        schema: String,
        /// The search path the session reported.
        found: String,
    },
    /// The schema does not exist.
    #[error("schema {schema} does not exist in database {database}; zpay expects its tables there and creates none (docs/configuration.md, Decisions)")]
    MissingSchema {
        /// The schema zpay looks in.
        schema: String,
        /// The database reached.
        database: String,
    },
    /// The role may not look into the schema.
    #[error("the role in DATABASE_URL has no USAGE on schema {schema}; grant it: GRANT USAGE ON SCHEMA {schema} TO <that role>")]
    NoUsage {
        /// The schema zpay looks in.
        schema: String,
    },
    /// Some of zpay's tables are not in the schema.
    #[error("schema {schema} lacks zpay's tables {}; zpay creates none (docs/configuration.md, Decisions)", tables.join(", "))]
    MissingTables {
        /// The schema zpay looks in.
        schema: String,
        /// The tables not found there.
        tables: Vec<&'static str>,
    },
    /// The role cannot read or insert into some tables.
    #[error("the role in DATABASE_URL cannot select from or insert into {} in schema {schema}; grant it: GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA {schema} TO <that role>", tables.join(", "))]
    NoTablePrivileges {
        /// The schema zpay looks in.
        schema: String,
        /// The tables the role cannot use.
        tables: Vec<&'static str>,
    },
}

/// Connection options for `url` that work in `schema`: a Neon pooled host
/// becomes its direct host, and every session's `search_path` is `schema`.
///
/// `schema` must be a plain lowercase identifier; it is sent as is.
///
/// # Errors
///
/// Returns [`InvalidUrl`] when `url` is not a PostgreSQL URL.
pub fn connect_options(url: &str, schema: &str) -> Result<PgConnectOptions, InvalidUrl> {
    // sqlx's parse errors do not quote the URL; keep it that way.
    let options: PgConnectOptions = url.parse().map_err(|error: sqlx::Error| InvalidUrl {
        reason: error.to_string(),
    })?;
    let options = match neon_direct_host(options.get_host()) {
        Some(direct) => options.host(&direct),
        None => options,
    };
    Ok(options.options([("search_path", schema)]))
}

/// The direct host of a Neon pooled host, or `None` for any other host.
///
/// Neon names a pooled endpoint by adding `-pooler` to the endpoint ID, the
/// first label of the host: `ep-cool-1-pooler.us-east-1.aws.neon.tech` is
/// pooled, `ep-cool-1.us-east-1.aws.neon.tech` is direct.
#[must_use]
pub fn neon_direct_host(host: &str) -> Option<String> {
    let (label, domain) = host.split_once('.')?;
    let endpoint = label.strip_suffix("-pooler")?;
    let is_neon = domain.ends_with(".neon.tech") || domain == "neon.tech";
    (is_neon && !endpoint.is_empty()).then(|| format!("{endpoint}.{domain}"))
}

/// Check that connections from `pool` find zpay's tables in `schema`: the
/// session's search path is `schema`, the schema exists and may be used,
/// and every table in [`TABLES`] is there and can be selected from and
/// inserted into. Reads the catalog only; changes nothing.
///
/// # Errors
///
/// Returns the first [`SchemaProblem`] found.
pub async fn check_schema(pool: &PgPool, schema: &str) -> Result<(), SchemaProblem> {
    let database_error = |source| SchemaProblem::Database {
        schema: schema.to_owned(),
        source,
    };
    let (search_path, database): (String, String) =
        sqlx::query_as("SELECT current_setting('search_path'), current_database()::text")
            .fetch_one(pool)
            .await
            .map_err(database_error)?;
    if search_path.trim() != schema {
        return Err(SchemaProblem::SearchPath {
            schema: schema.to_owned(),
            found: search_path,
        });
    }
    let usage: Option<bool> = sqlx::query_scalar(
        "SELECT has_schema_privilege(oid, 'USAGE') FROM pg_namespace WHERE nspname = $1",
    )
    .bind(schema)
    .fetch_optional(pool)
    .await
    .map_err(database_error)?;
    match usage {
        None => {
            return Err(SchemaProblem::MissingSchema {
                schema: schema.to_owned(),
                database,
            })
        }
        Some(false) => return Err(SchemaProblem::NoUsage { schema: schema.to_owned() }),
        Some(true) => {}
    }
    let present: Vec<(String, bool)> = sqlx::query_as(
        "SELECT c.relname::text, \
                has_table_privilege(c.oid, 'SELECT') AND has_table_privilege(c.oid, 'INSERT') \
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = $1 AND c.relkind IN ('r', 'p')",
    )
    .bind(schema)
    .fetch_all(pool)
    .await
    .map_err(database_error)?;
    table_problem(schema, &present).map_or(Ok(()), Err)
}

/// The problem with the tables found in `schema` (name, usable), if any.
fn table_problem(schema: &str, present: &[(String, bool)]) -> Option<SchemaProblem> {
    let usable = |table: &str| present.iter().find(|(name, _)| name == table).map(|(_, ok)| *ok);
    let missing: Vec<&'static str> =
        TABLES.iter().copied().filter(|table| usable(table).is_none()).collect();
    if !missing.is_empty() {
        return Some(SchemaProblem::MissingTables {
            schema: schema.to_owned(),
            tables: missing,
        });
    }
    let unusable: Vec<&'static str> =
        TABLES.iter().copied().filter(|table| usable(table) == Some(false)).collect();
    (!unusable.is_empty()).then(|| SchemaProblem::NoTablePrivileges {
        schema: schema.to_owned(),
        tables: unusable,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_neon_pooled_host_becomes_its_direct_host() {
        let cases = [
            (
                "ep-cool-darkness-a1b2bmt7-pooler.c-12.us-east-1.aws.neon.tech",
                Some("ep-cool-darkness-a1b2bmt7.c-12.us-east-1.aws.neon.tech"),
            ),
            (
                "ep-cool-1-pooler.eu-central-1.aws.neon.tech",
                Some("ep-cool-1.eu-central-1.aws.neon.tech"),
            ),
            ("ep-cool-1.eu-central-1.aws.neon.tech", None),
            ("db-pooler.example.com", None),
            ("-pooler.us-east-1.aws.neon.tech", None),
            ("ep-pooler-1.us-east-1.aws.neon.tech", None),
            ("localhost", None),
            ("127.0.0.1", None),
        ];
        for (host, expected) in cases {
            assert_eq!(neon_direct_host(host).as_deref(), expected, "{host}");
        }
    }

    #[test]
    fn options_go_direct_and_set_the_schema() {
        let options = connect_options(
            "postgresql://neondb_owner:secret@ep-cool-1-pooler.c-12.us-east-1.aws.neon.tech/neondb?sslmode=require",
            "zpay",
        )
        .unwrap();
        assert_eq!(options.get_host(), "ep-cool-1.c-12.us-east-1.aws.neon.tech");
        assert_eq!(options.get_database(), Some("neondb"));
        assert_eq!(options.get_username(), "neondb_owner");
        assert_eq!(options.get_options(), Some("-c search_path=zpay"));
    }

    #[test]
    fn a_plain_host_is_kept() {
        let options = connect_options("postgres://u:p@127.0.0.1:55432/postgres", "zpay").unwrap();
        assert_eq!(options.get_host(), "127.0.0.1");
        assert_eq!(options.get_port(), 55432);
        assert_eq!(options.get_options(), Some("-c search_path=zpay"));
    }

    #[test]
    fn an_invalid_url_is_refused_without_quoting_it() {
        let error = connect_options("postgres://user:hunter22@host:port/db", "zpay").unwrap_err();
        assert!(!error.to_string().contains("hunter22"), "{error}");
    }

    /// [`TABLES`] is exactly what the test schema creates, so a new table
    /// cannot be forgotten in the startup check.
    #[test]
    fn tables_match_the_test_schema() {
        let schema = include_str!("../tests/fixtures/schema.sql");
        let mut created: Vec<&str> = schema
            .lines()
            .filter_map(|line| line.strip_prefix("CREATE TABLE "))
            .filter_map(|rest| rest.split_whitespace().next())
            .collect();
        let mut expected = TABLES.to_vec();
        created.sort_unstable();
        expected.sort_unstable();
        assert_eq!(created, expected);
    }

    fn all_tables(usable: bool) -> Vec<(String, bool)> {
        TABLES.iter().map(|table| ((*table).to_owned(), usable)).collect()
    }

    #[test]
    fn every_usable_table_is_no_problem() {
        let mut present = all_tables(true);
        present.push(("_sqlx_migrations".to_owned(), false));
        assert!(table_problem("zpay", &present).is_none());
    }

    #[test]
    fn missing_tables_are_named() {
        let present: Vec<_> = all_tables(true)
            .into_iter()
            .filter(|(name, _)| name != "accounts" && name != "billing_products")
            .collect();
        let problem = table_problem("zpay", &present).unwrap().to_string();
        assert!(
            problem.starts_with("schema zpay lacks zpay's tables accounts, billing_products;"),
            "{problem}"
        );
    }

    #[test]
    fn unusable_tables_are_named_with_the_grant() {
        let present: Vec<_> = all_tables(true)
            .into_iter()
            .map(|(name, _)| {
                let usable = name != "compat_orders";
                (name, usable)
            })
            .collect();
        let problem = table_problem("zpay", &present).unwrap().to_string();
        assert!(problem.contains("into compat_orders in schema zpay"), "{problem}");
        assert!(problem.contains("ON ALL TABLES IN SCHEMA zpay"), "{problem}");
    }
}
