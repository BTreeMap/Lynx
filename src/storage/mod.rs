pub mod cached;
pub mod postgres;
pub mod trait_def;

pub use cached::{CachedStorage, RedirectTarget};
pub use postgres::PostgresStorage;
pub use trait_def::{
    ClickIncrement, OwnedClickError, SearchParams, SearchResult, Storage, StorageError,
    StorageResult,
};
