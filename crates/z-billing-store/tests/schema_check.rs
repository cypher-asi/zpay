//! The startup check of zpay's schema (`z_billing_store::database`) against a
//! disposable PostgreSQL server (`DATABASE_URL`), with the test schema loaded
//! into schema `zpay` the way production holds it.
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;
use z_billing_store::database::{check_schema, SchemaProblem};

const SCHEMA_SQL: &str = include_str!("fixtures/schema.sql");

/// Load the test schema into schema `zpay` of the test database.
async fn load_into_zpay(db: &PgPool) {
    let mut conn = db.acquire().await.unwrap();
    sqlx::raw_sql("CREATE SCHEMA zpay; SET search_path TO zpay;")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::raw_sql(SCHEMA_SQL).execute(&mut *conn).await.unwrap();
    sqlx::raw_sql("RESET search_path").execute(&mut *conn).await.unwrap();
}

/// A pool to the test database whose sessions work in `zpay`, as
/// `connect_options` opens them in production.
/// `login` is another role's (name, password); `None` keeps the test's role.
async fn zpay_pool(db: &PgPool, login: Option<(&str, &str)>) -> PgPool {
    let mut options: PgConnectOptions = (*db.connect_options()).clone();
    if let Some((user, password)) = login {
        options = options.username(user).password(password);
    }
    PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options.options([("search_path", "zpay")]))
        .await
        .unwrap()
}

#[sqlx::test(migrations = false)]
#[ignore = "requires disposable PostgreSQL (DATABASE_URL)"]
async fn tables_in_schema_zpay_pass_and_resolve_unqualified(db: PgPool) {
    load_into_zpay(&db).await;
    let pool = zpay_pool(&db, None).await;
    check_schema(&pool, "zpay").await.unwrap();
    // Unqualified names reach zpay's seeded catalog.
    let projects: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_projects")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(projects, 2);
}

#[sqlx::test(migrations = false)]
#[ignore = "requires disposable PostgreSQL (DATABASE_URL)"]
async fn a_session_without_the_search_path_is_reported(db: PgPool) {
    load_into_zpay(&db).await;
    let problem = check_schema(&db, "zpay").await.unwrap_err();
    assert!(matches!(problem, SchemaProblem::SearchPath { .. }), "{problem}");
}

#[sqlx::test(migrations = false)]
#[ignore = "requires disposable PostgreSQL (DATABASE_URL)"]
async fn a_missing_schema_is_reported(db: PgPool) {
    // The tables are in public, as before this change: zpay must say so.
    sqlx::raw_sql(SCHEMA_SQL).execute(&db).await.unwrap();
    let pool = zpay_pool(&db, None).await;
    let problem = check_schema(&pool, "zpay").await.unwrap_err();
    assert!(matches!(problem, SchemaProblem::MissingSchema { .. }), "{problem}");
    assert!(
        problem.to_string().starts_with("schema zpay does not exist in database "),
        "{problem}"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires disposable PostgreSQL (DATABASE_URL)"]
async fn a_missing_table_is_named(db: PgPool) {
    load_into_zpay(&db).await;
    sqlx::raw_sql("DROP TABLE zpay.usage_events").execute(&db).await.unwrap();
    let pool = zpay_pool(&db, None).await;
    let problem = check_schema(&pool, "zpay").await.unwrap_err();
    assert!(
        problem.to_string().starts_with("schema zpay lacks zpay's tables usage_events;"),
        "{problem}"
    );
}

#[sqlx::test(migrations = false)]
#[ignore = "requires disposable PostgreSQL (DATABASE_URL)"]
async fn missing_privileges_say_what_to_grant(db: PgPool) {
    load_into_zpay(&db).await;
    let role = format!("zpay_check_{}", uuid::Uuid::new_v4().simple());
    // A password too: CI's server authenticates by password, not trust.
    let password = uuid::Uuid::new_v4().simple().to_string();
    sqlx::raw_sql(&format!("CREATE ROLE {role} LOGIN PASSWORD '{password}'"))
        .execute(&db)
        .await
        .unwrap();

    let pool = zpay_pool(&db, Some((&role, &password))).await;
    let problem = check_schema(&pool, "zpay").await.unwrap_err();
    assert!(matches!(problem, SchemaProblem::NoUsage { .. }), "{problem}");
    assert!(problem.to_string().contains("GRANT USAGE ON SCHEMA zpay"), "{problem}");

    sqlx::raw_sql(&format!("GRANT USAGE ON SCHEMA zpay TO {role}"))
        .execute(&db)
        .await
        .unwrap();
    let problem = check_schema(&pool, "zpay").await.unwrap_err();
    assert!(matches!(problem, SchemaProblem::NoTablePrivileges { .. }), "{problem}");

    sqlx::raw_sql(&format!(
        "GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA zpay TO {role}"
    ))
    .execute(&db)
    .await
    .unwrap();
    check_schema(&pool, "zpay").await.unwrap();

    pool.close().await;
    sqlx::raw_sql(&format!("DROP OWNED BY {role}; DROP ROLE {role}"))
        .execute(&db)
        .await
        .unwrap();
}
