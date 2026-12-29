use axum::{
    extract::{Path, Query, State},
    Extension, Json,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use crate::analytics::{
    AnalyticsAggregate, AnalyticsEntry, AnalyticsGroupBy, AnalyticsKey, Visits,
};

use super::code_param::decode_code_path_param;
use super::handlers::{authorized_link, ApiError};
use crate::auth::AuthClaims;
use crate::cache::LinkCache;
use crate::db::visits::{self, Period};
use crate::tally::Waiting;

pub struct AnalyticsState {
    pub db: PgPool,
    pub links: Arc<LinkCache>,
    /// `None`: switched off.
    pub visits: Option<Arc<Visits>>,
}

impl AnalyticsState {
    /// What `read` finds in database, and what waits for it.
    async fn visits<T, R>(
        &self,
        code: &str,
        period: Period,
        read: impl Fn() -> R,
        mut add: impl FnMut(&mut T, &AnalyticsKey, i64),
    ) -> Result<T, ApiError>
    where
        R: Future<Output = sqlx::Result<T>>,
    {
        let found = match &self.visits {
            None => read().await,
            Some(visits) => {
                let add = |found: &mut T, waiting: &Waiting<AnalyticsKey>| {
                    waiting.each(|key, count| {
                        if *key.short_code == *code && period.holds(key.time_bucket) {
                            add(found, key, count);
                        }
                    });
                };
                visits.with_waiting(read, add).await
            }
        };
        found.map_err(|e| ApiError::Internal(format!("Failed to read analytics: {e}")))
    }
}

#[derive(Debug, Deserialize)]
pub struct AnalyticsQueryParams {
    pub start_time: Option<i64>,

    pub end_time: Option<i64>,

    pub group_by: Option<AnalyticsGroupBy>,

    #[serde(default = "default_limit")]
    pub limit: i64,
}

impl AnalyticsQueryParams {
    fn period(&self) -> Period {
        Period {
            start: self.start_time,
            end: self.end_time,
        }
    }
}

fn default_limit() -> i64 {
    100
}

#[derive(Debug, Serialize)]
pub struct AnalyticsResponse {
    pub entries: Vec<AnalyticsEntry>,
    pub total: usize,
    pub clicks: i64,
}

#[derive(Debug, Serialize)]
pub struct AnalyticsAggregateResponse {
    pub aggregates: Vec<AnalyticsAggregate>,
    pub total: usize,
    pub clicks: i64,
}

pub async fn get_analytics(
    State(state): State<Arc<AnalyticsState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
    Query(params): Query<AnalyticsQueryParams>,
) -> Result<Json<AnalyticsResponse>, ApiError> {
    let short_code = decode_code_path_param(&encoded_code)?;
    let link = authorized_link(&state.db, &state.links, &claims, &short_code).await?;

    let limit = params.limit.clamp(1, 1000);
    let period = params.period();

    let read = || visits::recent(&state.db, &short_code, period, limit);
    let entries = state.visits(
        &short_code,
        period,
        read,
        |entries, key, count| match entries.iter_mut().find(|entry| entry.is_of(key)) {
            Some(entry) => entry.visit_count += count,
            None => entries.push(AnalyticsEntry::new(key, count)),
        },
    );
    let mut entries = entries.await?;
    entries.sort_by_key(|entry| Reverse(entry.time_bucket));
    entries.truncate(limit as usize);
    Ok(Json(AnalyticsResponse {
        total: entries.len(),
        entries,
        clicks: link.clicks,
    }))
}

pub async fn get_analytics_aggregate(
    State(state): State<Arc<AnalyticsState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
    Query(params): Query<AnalyticsQueryParams>,
) -> Result<Json<AnalyticsAggregateResponse>, ApiError> {
    let short_code = decode_code_path_param(&encoded_code)?;
    let link = authorized_link(&state.db, &state.links, &claims, &short_code).await?;

    let limit = params.limit.clamp(1, 1000);
    let group_by = params.group_by.unwrap_or(AnalyticsGroupBy::Country);

    let period = params.period();
    let read = async || {
        let stored = visits::summed(&state.db, &short_code, period, group_by, limit).await?;
        let sums = stored
            .into_iter()
            .map(|sum| (sum.dimension, sum.visit_count));
        Ok(sums.collect::<HashMap<_, _>>())
    };
    let sums = state.visits(&short_code, period, read, |sums, key, count| {
        *sums.entry(group_by.name(&key.common())).or_insert(0) += count;
    });
    let mut aggregates: Vec<_> = sums
        .await?
        .into_iter()
        .map(|(dimension, visit_count)| AnalyticsAggregate {
            dimension,
            visit_count,
        })
        .collect();
    // Name decides between equals: else they change places with every read.
    aggregates.sort_by(|a, b| {
        let order = b.visit_count.cmp(&a.visit_count);
        order.then_with(|| a.dimension.cmp(&b.dimension))
    });
    aggregates.truncate(limit as usize);

    Ok(Json(AnalyticsAggregateResponse {
        total: aggregates.len(),
        aggregates,
        clicks: link.clicks,
    }))
}
