#![cfg(feature = "embedded-test-db")]

use crate::common;

use std::path::PathBuf;
use std::str::FromStr;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection, PgConnection, PgPool};

struct MigrationDb {
    name: String,
    pool: PgPool,
}

impl MigrationDb {
    async fn create() -> anyhow::Result<Self> {
        let session = coppice_server::db::session_database_url().await?;
        let name = coppice_server::db::fresh_case_database_name();
        let mut admin = admin_connection(&session).await?;
        sqlx::query(&format!("CREATE DATABASE {name}"))
            .execute(&mut admin)
            .await?;
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(connect_options(&session, &name)?)
            .await?;
        Ok(Self { name, pool })
    }

    async fn apply_before(&self, version: i64) -> anyhow::Result<()> {
        for (file_version, path) in migration_files() {
            if file_version >= version {
                break;
            }
            apply_file(&self.pool, &path).await?;
        }
        Ok(())
    }

    async fn apply_version(&self, version: i64) -> anyhow::Result<()> {
        let path = migration_files()
            .into_iter()
            .find(|(file_version, _)| *file_version == version)
            .map(|(_, path)| path)
            .unwrap_or_else(|| panic!("migration {version} is missing"));
        apply_file(&self.pool, &path).await
    }

    async fn close(self) {
        self.pool.close().await;
        if let Ok(session) = coppice_server::db::session_database_url().await {
            if let Ok(mut admin) = admin_connection(&session).await {
                let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {}", self.name))
                    .execute(&mut admin)
                    .await;
            }
        }
    }
}

fn migration_files() -> Vec<(i64, PathBuf)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("read migrations") {
        let path = entry.expect("migration entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("sql") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let version = name
            .split('_')
            .next()
            .and_then(|version| version.parse::<i64>().ok());
        if let Some(version) = version {
            files.push((version, path));
        }
    }
    files.sort_by_key(|(version, _)| *version);
    files
}

async fn apply_file(pool: &PgPool, path: &PathBuf) -> anyhow::Result<()> {
    let sql = std::fs::read_to_string(path)?;
    sqlx::raw_sql(&sql)
        .execute(pool)
        .await
        .map_err(|err| anyhow::anyhow!("migration {}: {err}", path.display()))?;
    Ok(())
}

async fn admin_connection(session_url: &str) -> anyhow::Result<PgConnection> {
    PgConnection::connect_with(&connect_options(session_url, "postgres")?)
        .await
        .map_err(Into::into)
}

fn connect_options(session_url: &str, database: &str) -> anyhow::Result<PgConnectOptions> {
    Ok(PgConnectOptions::from_str(session_url)?.database(database))
}

#[tokio::test]
async fn migration_093_backfills_serial_chain_for_plan_splits() {
    if !common::db_available().await {
        eprintln!("skipping: postgres not available");
        return;
    }
    let db = MigrationDb::create().await.expect("fresh database");
    db.apply_before(93).await.expect("migrations before 093");

    // Exactly 12-char short ids satisfy *_id_format after 082.
    let board_id = "board093spl1";
    let parent_id = "parent093sp1";
    let child_a = "childa093sp1";
    let child_b = "childb093sp1";
    let child_c = "childc093sp1";
    let other_parent = "otherp093sp1";
    let other_a = "othera093sp1";
    let other_b = "otherb093sp1";
    let lone = "lonetkt093s1";

    sqlx::query("INSERT INTO boards (id, name, slug) VALUES ($1, 'split deps', 'split-deps-093')")
        .bind(board_id)
        .execute(&db.pool)
        .await
        .expect("board");

    for (id, title, parent) in [
        (parent_id, "parent", None),
        (child_a, "a", Some(parent_id)),
        (child_b, "b", Some(parent_id)),
        (child_c, "c", Some(parent_id)),
        (other_parent, "other parent", None),
        (other_a, "other a", Some(other_parent)),
        (other_b, "other b", Some(other_parent)),
        (lone, "lone", None),
    ] {
        sqlx::query(
            r#"
            INSERT INTO tickets (id, board_id, title, description, status, parent_ticket_id, created_by)
            VALUES ($1, $2, $3, '', 'backlog', $4, 'test')
            "#,
        )
        .bind(id)
        .bind(board_id)
        .bind(title)
        .bind(parent)
        .execute(&db.pool)
        .await
        .expect("ticket");
    }

    sqlx::query(
        r#"
        INSERT INTO ticket_plan_splits (parent_ticket_id, child_order)
        VALUES ($1, $2)
        "#,
    )
    .bind(parent_id)
    .bind(&[child_a, child_b, child_c][..])
    .execute(&db.pool)
    .await
    .expect("plan split");

    sqlx::query(
        r#"
        INSERT INTO ticket_plan_splits (parent_ticket_id, child_order)
        VALUES ($1, $2)
        "#,
    )
    .bind(other_parent)
    .bind(&[other_a, other_b][..])
    .execute(&db.pool)
    .await
    .expect("other plan split");

    // Pre-existing link must stay; migration is idempotent via ON CONFLICT.
    sqlx::query(
        r#"
        INSERT INTO ticket_dependencies (ticket_id, depends_on_ticket_id)
        VALUES ($1, $2)
        "#,
    )
    .bind(other_b)
    .bind(other_a)
    .execute(&db.pool)
    .await
    .expect("existing link");

    db.apply_version(93).await.expect("migration 093");

    let links: Vec<(String, String)> = sqlx::query_as(
        r#"
        SELECT ticket_id, depends_on_ticket_id
        FROM ticket_dependencies
        ORDER BY ticket_id, depends_on_ticket_id
        "#,
    )
    .fetch_all(&db.pool)
    .await
    .expect("links");

    assert_eq!(
        links,
        vec![
            (child_b.to_string(), child_a.to_string()),
            (child_c.to_string(), child_b.to_string()),
            (other_b.to_string(), other_a.to_string()),
        ]
    );

    let lone_deps: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ticket_dependencies WHERE ticket_id = $1 OR depends_on_ticket_id = $1",
    )
    .bind(lone)
    .fetch_one(&db.pool)
    .await
    .expect("lone");
    assert_eq!(lone_deps, 0);

    // Idempotent re-run.
    db.apply_version(93).await.expect("migration 093 again");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM ticket_dependencies")
        .fetch_one(&db.pool)
        .await
        .expect("count");
    assert_eq!(count, 3);

    db.close().await;
}
