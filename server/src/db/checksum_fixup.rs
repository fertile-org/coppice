use std::str::FromStr;

use coppice_migrations::{MIGRATOR, REWRITTEN_MIGRATIONS};
use sqlx::migrate::MigrateError;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection, PgConnection, PgPool};

use crate::db::pool::migrate_pool;
use crate::db::{fresh_case_database_name, session_database_url, shared_test_pool};

async fn stored_checksum(pool: &sqlx::PgPool, version: i64) -> Vec<u8> {
    sqlx::query_scalar("SELECT checksum FROM _sqlx_migrations WHERE version = $1")
        .bind(version)
        .fetch_one(pool)
        .await
        .expect("stored checksum")
}

fn current_checksum(version: i64) -> Vec<u8> {
    MIGRATOR
        .iter()
        .find(|migration| migration.version == version)
        .expect("migration exists")
        .checksum
        .to_vec()
}

#[tokio::test]
async fn fixup_rewrites_known_old_checksums() {
    let pool = shared_test_pool().await.expect("pool");
    for (version, old) in REWRITTEN_MIGRATIONS {
        sqlx::query("UPDATE _sqlx_migrations SET checksum = decode($1, 'hex') WHERE version = $2")
            .bind(old)
            .bind(version)
            .execute(&pool)
            .await
            .expect("set old checksum");
    }

    migrate_pool(&pool).await.expect("migrate after fix-up");

    for (version, _) in REWRITTEN_MIGRATIONS {
        assert_eq!(
            stored_checksum(&pool, *version).await,
            current_checksum(*version)
        );
    }
}

#[tokio::test]
async fn fixup_leaves_unknown_checksums() {
    let pool = shared_test_pool().await.expect("pool");
    sqlx::query(
        "UPDATE _sqlx_migrations SET checksum = decode(repeat('00', 48), 'hex') WHERE version = 1",
    )
    .execute(&pool)
    .await
    .expect("set unknown checksum");

    let error = migrate_pool(&pool).await.expect_err("checksum mismatch");
    assert!(
        matches!(
            error.downcast_ref::<MigrateError>(),
            Some(MigrateError::VersionMismatch(1))
        ),
        "unexpected error: {error:?}"
    );
    assert_eq!(stored_checksum(&pool, 1).await, vec![0u8; 48]);
}

/// pgvector cannot be installed here (no `vector.so`), so databases that still
/// carry the extension are covered only by checking the migration exists. It
/// must come after 027, which drops the last `vector` columns.
#[test]
fn a_migration_drops_leftover_vector_extension() {
    assert!(
        MIGRATOR
            .iter()
            .any(|m| m.version > 27 && m.sql.contains("DROP EXTENSION IF EXISTS vector;")),
        "no migration after 027 drops the vector extension"
    );
}

#[tokio::test]
async fn migrated_database_has_no_vector_extension() {
    let pool = shared_test_pool().await.expect("pool");
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM pg_extension WHERE extname = 'vector'")
            .fetch_one(&pool)
            .await
            .expect("count vector extension");
    assert_eq!(count, 0);
}

const MIGRATIONS_TABLE: &str = r#"
CREATE TABLE IF NOT EXISTS _sqlx_migrations (
    version BIGINT PRIMARY KEY,
    description TEXT NOT NULL,
    installed_on TIMESTAMPTZ NOT NULL DEFAULT now(),
    success BOOLEAN NOT NULL,
    checksum BYTEA NOT NULL,
    execution_time BIGINT NOT NULL
);
"#;

/// A database that started while three files shared version 94 keeps whichever
/// file ran first. Repair must apply the roster change, keep the change that
/// already landed, and still apply the one that never ran.
#[tokio::test]
async fn colliding_version_94_is_repaired_without_reapplying_the_recorded_file() {
    for recorded in [95_i64, 96] {
        let db = CaseDb::create().await;
        replay_history(&db.pool, recorded).await;
        migrate_pool(&db.pool).await.unwrap_or_else(|err| {
            panic!("migrate after recording version {recorded} as 94: {err}")
        });

        assert!(
            has_column(&db.pool, "agents", "archived_at").await,
            "version {recorded} recorded as 94 did not gain archived_at"
        );
        assert!(
            has_column(&db.pool, "boards", "default_repo_id").await,
            "version {recorded} recorded as 94 did not keep or add default_repo_id"
        );
        assert!(
            has_column(&db.pool, "tickets", "auto_merge").await,
            "version {recorded} recorded as 94 did not keep or add auto_merge"
        );
        assert_eq!(
            stored_checksum(&db.pool, 94).await,
            current_checksum(94),
            "version 94 checksum was not retargeted at the roster migration"
        );
        for version in [95_i64, 96] {
            let present: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version = $1 AND success)",
            )
            .bind(version)
            .fetch_one(&db.pool)
            .await
            .expect("version row");
            assert!(
                present,
                "version {version} missing after recording {recorded} as 94"
            );
        }

        migrate_pool(&db.pool)
            .await
            .unwrap_or_else(|err| panic!("second migrate after repair of {recorded}: {err}"));
        db.close().await;
    }
}

/// The file directory order often commits the roster migration as version 94
/// and never reaches 95 or 96. The next startup must apply those two only.
#[tokio::test]
async fn roster_recorded_as_version_94_then_applies_95_and_96() {
    let pool = shared_test_pool().await.expect("pool");
    let roster_checksum = current_checksum(94);
    assert_eq!(stored_checksum(&pool, 94).await, roster_checksum);

    sqlx::query("ALTER TABLE boards DROP COLUMN default_repo_id")
        .execute(&pool)
        .await
        .expect("drop default_repo_id");
    sqlx::query("ALTER TABLE tickets DROP COLUMN auto_merge")
        .execute(&pool)
        .await
        .expect("drop auto_merge");
    sqlx::query("DELETE FROM _sqlx_migrations WHERE version IN (95, 96)")
        .execute(&pool)
        .await
        .expect("forget versions 95 and 96");

    migrate_pool(&pool)
        .await
        .expect("apply 95 and 96 after roster-only version 94");

    assert!(has_column(&pool, "boards", "default_repo_id").await);
    assert!(has_column(&pool, "tickets", "auto_merge").await);
    assert_eq!(stored_checksum(&pool, 94).await, roster_checksum);
    for version in [95_i64, 96] {
        let present: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version = $1 AND success)",
        )
        .bind(version)
        .fetch_one(&pool)
        .await
        .expect("version row");
        assert!(present, "version {version} was not applied");
    }
    migrate_pool(&pool)
        .await
        .expect("second migrate is a no-op");
}

#[tokio::test]
async fn repair_leaves_an_unknown_version_94_checksum() {
    let pool = shared_test_pool().await.expect("pool");
    sqlx::query(
        "UPDATE _sqlx_migrations SET checksum = decode(repeat('00', 48), 'hex') WHERE version = 94",
    )
    .execute(&pool)
    .await
    .expect("set unknown checksum");

    let error = migrate_pool(&pool).await.expect_err("checksum mismatch");
    assert!(
        matches!(
            error.downcast_ref::<MigrateError>(),
            Some(MigrateError::VersionMismatch(94))
        ),
        "unexpected error: {error:?}"
    );
    assert_eq!(stored_checksum(&pool, 94).await, vec![0u8; 48]);
    assert!(has_column(&pool, "agents", "archived_at").await);
}

struct CaseDb {
    name: String,
    pool: PgPool,
}

impl CaseDb {
    async fn create() -> Self {
        let session = session_database_url().await.expect("embedded postgres");
        let name = fresh_case_database_name();
        let mut admin = admin_connection(&session).await;
        sqlx::query(&format!("CREATE DATABASE {name}"))
            .execute(&mut admin)
            .await
            .expect("create case database");
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(connect_options(&session, &name))
            .await
            .expect("connect case database");
        Self { name, pool }
    }

    async fn close(self) {
        self.pool.close().await;
        if let Ok(session) = session_database_url().await {
            let mut admin = admin_connection(&session).await;
            let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {}", self.name))
                .execute(&mut admin)
                .await;
        }
    }
}

async fn replay_history(pool: &PgPool, recorded_as_94: i64) {
    sqlx::raw_sql(MIGRATIONS_TABLE)
        .execute(pool)
        .await
        .expect("create _sqlx_migrations");
    for migration in MIGRATOR.iter() {
        if migration.version >= 94 {
            break;
        }
        apply_migration(pool, migration).await;
        record_migration(pool, migration.version, migration).await;
    }
    let recorded = MIGRATOR
        .iter()
        .find(|migration| migration.version == recorded_as_94)
        .unwrap_or_else(|| panic!("migration {recorded_as_94} missing"));
    apply_migration(pool, recorded).await;
    record_migration(pool, 94, recorded).await;
}

async fn apply_migration(pool: &PgPool, migration: &sqlx::migrate::Migration) {
    sqlx::raw_sql(migration.sql.as_ref())
        .execute(pool)
        .await
        .unwrap_or_else(|err| panic!("replay migration {}: {err}", migration.version));
}

async fn record_migration(pool: &PgPool, version: i64, migration: &sqlx::migrate::Migration) {
    sqlx::query(
        r#"
        INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
        VALUES ($1, $2, TRUE, $3, -1)
        "#,
    )
    .bind(version)
    .bind(migration.description.as_ref())
    .bind(migration.checksum.as_ref())
    .execute(pool)
    .await
    .unwrap_or_else(|err| panic!("record migration {version}: {err}"));
}

async fn has_column(pool: &PgPool, table: &str, column: &str) -> bool {
    sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public' AND table_name = $1 AND column_name = $2
        )
        "#,
    )
    .bind(table)
    .bind(column)
    .fetch_one(pool)
    .await
    .expect("column lookup")
}

async fn admin_connection(session_url: &str) -> PgConnection {
    PgConnection::connect_with(&connect_options(session_url, "postgres"))
        .await
        .expect("admin connection")
}

fn connect_options(session_url: &str, database: &str) -> PgConnectOptions {
    PgConnectOptions::from_str(session_url)
        .expect("parse session url")
        .database(database)
}
