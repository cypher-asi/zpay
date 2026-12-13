//! Opening zpay's database and checking that it finds its tables there.
//!
//! The service binary and the Vercel function both connect through
//! [`connect`]: every connection works in the schema of the
//! `database_schema` setting ([`z_billing_store::database`]), and a check at
//! startup logs, and reports in `/health`, whether zpay's tables are there.
//! A failed check does not stop startup: `/health`, the static pages and the
//! routes that need no tables keep answering, and the log says what to fix.

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use z_billing_store::database::{self, InvalidUrl};

/// What the startup check found, as `/health` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DatabaseCheck {
    /// Every table zpay uses is in its schema and usable.
    Ok,
    /// What is wrong, in words that say what to fix.
    Problem(String),
}

impl DatabaseCheck {
    /// The `/health` text: `ok`, or the problem.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Ok => "ok",
            Self::Problem(problem) => problem,
        }
    }
}

/// The database could not be opened at all.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    /// `DATABASE_URL` is not a PostgreSQL URL.
    #[error(transparent)]
    InvalidUrl(#[from] InvalidUrl),
    /// No connection could be made.
    #[error("cannot reach PostgreSQL: {0}")]
    Unreachable(#[source] sqlx::Error),
}

/// Open a pool of at most `max_connections` to `url`, working in `schema`,
/// and check once that zpay's tables are there. The check's outcome is
/// logged and returned; only a URL that cannot be used is an error.
///
/// # Errors
///
/// Returns [`ConnectError`] when the URL is invalid or the database cannot be
/// reached.
pub async fn connect(
    url: &str,
    schema: &str,
    max_connections: u32,
) -> Result<(PgPool, DatabaseCheck), ConnectError> {
    let options = database::connect_options(url, schema)?;
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .connect_with(options)
        .await
        .map_err(ConnectError::Unreachable)?;
    let check = match database::check_schema(&pool, schema).await {
        Ok(()) => {
            tracing::info!(schema, "zpay's tables found in schema {schema}");
            DatabaseCheck::Ok
        }
        Err(problem) => {
            tracing::error!(
                schema,
                "zpay cannot use its tables, so billing routes and Stripe webhooks will fail: {problem}"
            );
            DatabaseCheck::Problem(problem.to_string())
        }
    };
    Ok((pool, check))
}

#[cfg(test)]
mod tests {
    use super::DatabaseCheck;

    #[test]
    fn health_text_is_ok_or_the_problem() {
        assert_eq!(DatabaseCheck::Ok.as_str(), "ok");
        assert_eq!(
            DatabaseCheck::Problem("schema zpay does not exist".into()).as_str(),
            "schema zpay does not exist"
        );
    }
}
