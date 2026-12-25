use std::path::Path;

use rusqlite::{Connection, Transaction};

use super::DatabaseError;

pub trait Database: Send + Sync + 'static {
    fn with_connection<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Connection) -> Result<T, DatabaseError>;

    fn with_read_connection<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Connection) -> Result<T, DatabaseError>;

    fn with_write_connection<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Connection) -> Result<T, DatabaseError>;

    fn with_transaction<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Transaction) -> Result<T, DatabaseError>;

    fn with_rw_transaction<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Transaction) -> Result<T, DatabaseError>;

    fn run_optimize(&self) -> Result<(), DatabaseError>;

    fn vacuum(&self) -> Result<(), DatabaseError>;

    fn is_for_app_local_data_dir(&self, app_local_data_dir: &Path) -> bool;

    fn register_active_live_draft(&self, _history_id: &str) {}

    fn unregister_active_live_draft(&self, _history_id: &str) {}

    fn is_active_live_draft(&self, _history_id: &str) -> bool {
        false
    }
}

impl Database for super::Database {
    fn with_connection<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Connection) -> Result<T, DatabaseError>,
    {
        super::Database::with_connection(self, f)
    }

    fn with_read_connection<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Connection) -> Result<T, DatabaseError>,
    {
        super::Database::with_read_connection(self, f)
    }

    fn with_write_connection<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Connection) -> Result<T, DatabaseError>,
    {
        super::Database::with_write_connection(self, f)
    }

    fn with_transaction<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Transaction) -> Result<T, DatabaseError>,
    {
        super::Database::with_transaction(self, f)
    }

    fn with_rw_transaction<F, T>(&self, f: F) -> Result<T, DatabaseError>
    where
        F: FnOnce(&Transaction) -> Result<T, DatabaseError>,
    {
        super::Database::with_rw_transaction(self, f)
    }

    fn run_optimize(&self) -> Result<(), DatabaseError> {
        super::Database::run_optimize(self)
    }

    fn vacuum(&self) -> Result<(), DatabaseError> {
        super::Database::vacuum(self)
    }

    fn is_for_app_local_data_dir(&self, app_local_data_dir: &Path) -> bool {
        super::Database::is_for_app_local_data_dir(self, app_local_data_dir)
    }

    fn register_active_live_draft(&self, history_id: &str) {
        super::Database::register_active_live_draft(self, history_id);
    }

    fn unregister_active_live_draft(&self, history_id: &str) {
        super::Database::unregister_active_live_draft(self, history_id);
    }

    fn is_active_live_draft(&self, history_id: &str) -> bool {
        super::Database::is_active_live_draft(self, history_id)
    }
}
