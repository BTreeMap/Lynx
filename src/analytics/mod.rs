//! Visits by hour and place.

pub mod ip_extractor;
mod models;
mod places;
mod storage;

use std::time::Duration;

use sqlx::PgPool;

pub use ip_extractor::extract_client_ip;
pub use models::{AnalyticsEvent, AnalyticsKey};
pub use places::{Place, Places};
pub use storage::{AnalyticsAggregate, AnalyticsEntry, AnalyticsGroupBy, Common};

use crate::db;
use crate::tally::Tally;

pub type Visits = Tally<AnalyticsEvent, AnalyticsKey>;

/// Address goes no further than here: only its place is kept.
pub fn start(db: PgPool, mut places: Places, save_every: Duration) -> Visits {
    let key = move |event: AnalyticsEvent| {
        let place = places.of(event.client_ip);
        (
            AnalyticsKey::new(event.short_code, event.timestamp, place),
            1,
        )
    };
    Tally::start(save_every, key, move |sums| {
        let db = db.clone();
        async move { db::visits::add(&db, &sums).await }
    })
}
