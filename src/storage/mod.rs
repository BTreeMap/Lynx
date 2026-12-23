mod browse;
pub mod cached;
mod forget_emails;
pub mod postgres;
pub mod sqlite;
pub mod trait_def;

pub use cached::{CachedStorage, RedirectTarget};
pub use postgres::PostgresStorage;
pub use sqlite::SqliteStorage;
pub use trait_def::{
    ClickIncrement, OwnedClickError, SearchParams, SearchResult, Storage, StorageError,
    StorageResult,
};
