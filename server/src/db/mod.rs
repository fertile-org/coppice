mod pool;

#[cfg(all(test, feature = "embedded-test-db"))]
mod checksum_fixup;

#[cfg(feature = "embedded-test-db")]
mod test_embed;

pub use pool::{
    connect_and_migrate, connect_and_migrate_for_tests, shared_test_pool, truncate_test_workspace,
    APP_POOL_MAX_CONNECTIONS,
};

#[cfg(feature = "embedded-test-db")]
pub use test_embed::{
    embedded_pg_install_dir, embedded_test_pool, fresh_case_database_name, session_database_url,
    use_external_test_db,
};
