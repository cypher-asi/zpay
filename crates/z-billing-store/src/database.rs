//! How zpay reaches its PostgreSQL database.
//!
//! zpay keeps all of its tables, and its own `_sqlx_migrations`, in the
//! schema [`SCHEMA`]. Production is the Postgres database Vercel's Neon
//! integration created (`neondb`), which other software shares: zauth's zid
//! keeps `public.zid_kv` and its own `public._sqlx_migrations` there, and
//! Neon Auth keeps the `neon_auth` schema. Every zpay connection is opened
//! with `search_path` set to [`SCHEMA`] in the startup packet, so unqualified
//! names resolve to zpay's tables and nothing else; zpay never writes outside
//! its schema.
//!
//! Neon's pooler (`PgBouncer` in transaction mode) refuses a `search_path`
//! startup option, so [`connect_options`] replaces a Neon pooled host
//! (`ep-…-pooler.<region>.aws.neon.tech`) with its direct host (the same name
//! without `-pooler`, the host of Neon's `DATABASE_URL_UNPOOLED`), which
//! takes the same credentials. Migrations need a direct connection anyway.
//! See docs/production-migrations.md.

use sqlx::postgres::PgConnectOptions;
use sqlx::PgConnection;

/// The schema that holds zpay's tables and its migration records.
pub const SCHEMA: &str = "zpay";

/// The URL could not be parsed. The message never quotes the URL.
#[derive(Debug, thiserror::Error)]
#[error("the database URL is not a valid PostgreSQL URL ({reason})")]
pub struct InvalidUrl {
    reason: String,
}

/// A connection that would not resolve names in [`SCHEMA`].
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// The session's `search_path` could not be read.
    #[error("cannot read the session's search_path: {0}")]
    Database(#[from] sqlx::Error),
    /// The server did not apply the `search_path` startup option.
    #[error("the session's search_path is {found}, not {SCHEMA}: the server ignored the startup option, so zpay would not see its own tables; nothing was changed")]
    SearchPath {
        /// What the session reported.
        found: String,
    },
}

/// Connection options for zpay's database named by `url`: a Neon pooled host
/// becomes its direct host, and the session's `search_path` is [`SCHEMA`].
///
/// # Errors
///
/// Returns [`InvalidUrl`] when `url` is not a PostgreSQL URL.
pub fn connect_options(url: &str) -> Result<PgConnectOptions, InvalidUrl> {
    // sqlx's parse errors do not quote the URL; keep it that way.
    let options: PgConnectOptions = url.parse().map_err(|error: sqlx::Error| InvalidUrl {
        reason: error.to_string(),
    })?;
    let options = match neon_direct_host(options.get_host()) {
        Some(direct) => options.host(&direct),
        None => options,
    };
    Ok(options.options([("search_path", SCHEMA)]))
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

/// Check that the session resolves names in [`SCHEMA`] only, as the
/// connection options ask. A server or proxy that drops the startup option
/// would leave the default `search_path`, where zpay's tables are not.
///
/// # Errors
///
/// Returns [`SessionError`] when the path cannot be read or is another one.
pub async fn verify_session(conn: &mut PgConnection) -> Result<(), SessionError> {
    let found: String = sqlx::query_scalar("SELECT current_setting('search_path')")
        .fetch_one(conn)
        .await?;
    if found.trim() == SCHEMA {
        Ok(())
    } else {
        Err(SessionError::SearchPath { found })
    }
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
        )
        .unwrap();
        assert_eq!(options.get_host(), "ep-cool-1.c-12.us-east-1.aws.neon.tech");
        assert_eq!(options.get_database(), Some("neondb"));
        assert_eq!(options.get_username(), "neondb_owner");
        assert_eq!(options.get_options(), Some("-c search_path=zpay"));
    }

    #[test]
    fn a_plain_host_is_kept() {
        let options = connect_options("postgres://u:p@127.0.0.1:55432/postgres").unwrap();
        assert_eq!(options.get_host(), "127.0.0.1");
        assert_eq!(options.get_port(), 55432);
        assert_eq!(options.get_options(), Some("-c search_path=zpay"));
    }

    #[test]
    fn an_invalid_url_is_refused_without_quoting_it() {
        let error = connect_options("postgres://user:hunter22@host:port/db").unwrap_err();
        assert!(!error.to_string().contains("hunter22"), "{error}");
    }
}
