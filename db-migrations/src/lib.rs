use anyhow::Context;
use sqlx::PgPool;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../server/migrations");

/// SHA-384 checksums of migrations that were rewritten in place to drop pgvector.
/// Databases migrated before the rewrite still record these values.
pub const REWRITTEN_MIGRATIONS: &[(i64, &str)] = &[
    (
        1,
        "2fef5c46864881be63c0a3fba552c77843ec9b005138d8b90a3830bcb70186d76c065d5148fcacc092cd4ca1c8d73264",
    ),
    (
        13,
        "a161959585092fbf655fe12673fd85b62e70eb1d4570701cde655aa3ac571515495282d92322c75e7fb22299367157e9",
    ),
];

pub async fn run_migrations(pool: &PgPool) -> anyhow::Result<()> {
    let fixed = fix_rewritten_migration_checksums(pool).await?;
    if fixed > 0 {
        tracing::info!(
            rows = fixed,
            "updated checksums of migrations rewritten to drop pgvector"
        );
    }
    repair_colliding_version_94(pool).await?;
    MIGRATOR.run(pool).await?;
    Ok(())
}

/// Versions 94, 95, and 96 shipped together as three files all numbered 94.
/// SQLx applies the first file and commits it, then the next insert into
/// `_sqlx_migrations` hits the primary key and rolls that file back. A database
/// that started during that window has version 94 recorded as whichever file
/// the directory order ran first, and is missing the other two.
///
/// `094_agent_roster_archive.sql` stays version 94, so a database that already
/// recorded that file keeps a matching checksum. When version 94 is one of the
/// other two checksums, claim that row (`UPDATE ... WHERE checksum =` the old
/// value), apply the roster migration, and record the file that already ran
/// under 95 or 96 so it is not applied twice. A second startup blocks on the
/// row update, then sees zero rows and leaves the repair to the winner.
async fn repair_colliding_version_94(pool: &PgPool) -> anyhow::Result<()> {
    let has_migrations_table: bool =
        sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
            .fetch_one(pool)
            .await?;
    if !has_migrations_table {
        return Ok(());
    }

    let stored: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT checksum FROM _sqlx_migrations WHERE version = 94")
            .fetch_optional(pool)
            .await?;
    let Some(stored) = stored else {
        return Ok(());
    };

    let roster = migration(94)?;
    if stored.as_slice() == roster.checksum.as_ref() {
        return Ok(());
    }

    let mut already = None;
    for version in [95_i64, 96] {
        let candidate = migration(version)?;
        if stored.as_slice() == candidate.checksum.as_ref() {
            already = Some(candidate);
            break;
        }
    }
    let Some(already) = already else {
        return Ok(());
    };

    let mut tx = pool
        .begin()
        .await
        .context("begin version 94 collision repair")?;
    // Claim the row before running SQL. A second startup blocks on this
    // UPDATE, then sees zero rows once the first transaction commits, and
    // does not apply the roster migration twice.
    let claimed = sqlx::query(
        r#"
        UPDATE _sqlx_migrations
        SET checksum = $1, description = $2
        WHERE version = 94 AND checksum = $3
        "#,
    )
    .bind(roster.checksum.as_ref())
    .bind(roster.description.as_ref())
    .bind(stored.as_slice())
    .execute(&mut *tx)
    .await
    .context("claim version 94 for the roster migration")?
    .rows_affected();
    if claimed == 0 {
        tx.rollback()
            .await
            .context("release version 94 claim")?;
        return Ok(());
    }
    sqlx::raw_sql(roster.sql.as_ref())
        .execute(&mut *tx)
        .await
        .context("apply roster migration while repairing version 94")?;
    sqlx::query(
        r#"
        INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
        VALUES ($1, $2, TRUE, $3, -1)
        "#,
    )
    .bind(already.version)
    .bind(already.description.as_ref())
    .bind(already.checksum.as_ref())
    .execute(&mut *tx)
    .await
    .context("record the migration that already ran under version 94")?;
    tx.commit()
        .await
        .context("commit version 94 collision repair")?;
    tracing::info!(
        applied_version = already.version,
        "repaired a database that stored another migration as version 94"
    );
    Ok(())
}

fn migration(version: i64) -> anyhow::Result<&'static sqlx::migrate::Migration> {
    MIGRATOR
        .iter()
        .find(|migration| migration.version == version)
        .ok_or_else(|| anyhow::anyhow!("migration {version} is not in the migrator"))
}

/// Replaces pre-rewrite checksums with the current ones so `MIGRATOR.run` accepts old databases.
/// Unknown checksums are left alone so sqlx still reports genuine mismatches.
pub async fn fix_rewritten_migration_checksums(pool: &PgPool) -> anyhow::Result<u64> {
    let has_migrations_table: bool =
        sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
            .fetch_one(pool)
            .await?;
    if !has_migrations_table {
        return Ok(0);
    }

    let mut updated = 0;
    for (version, old_checksum) in REWRITTEN_MIGRATIONS {
        let Some(migration) = MIGRATOR.iter().find(|m| m.version == *version) else {
            continue;
        };
        updated += sqlx::query(
            r#"
            UPDATE _sqlx_migrations
            SET checksum = $1
            WHERE version = $2 AND checksum = decode($3, 'hex')
            "#,
        )
        .bind(migration.checksum.as_ref())
        .bind(version)
        .bind(old_checksum)
        .execute(pool)
        .await?
        .rows_affected();
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_versions_are_unique() {
        let mut versions = std::collections::BTreeMap::<i64, Vec<String>>::new();
        for migration in MIGRATOR.iter() {
            versions.entry(migration.version).or_default().push(format!(
                "{:?} {}",
                migration.migration_type, migration.description
            ));
        }
        let dupes: Vec<_> = versions
            .iter()
            .filter(|(_, names)| names.len() > 1)
            .collect();
        assert!(dupes.is_empty(), "duplicate migration versions: {dupes:?}");
        assert!(
            versions.len() >= 38,
            "expected migrations, got {versions:?}"
        );
    }
}
