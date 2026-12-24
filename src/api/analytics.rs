use axum::{
    extract::{Path, Query, State},
    Extension, Json,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::sync::Arc;

use crate::analytics::{AnalyticsAggregate, AnalyticsAggregator, AnalyticsEntry, AnalyticsGroupBy};

use super::code_param::decode_code_path_param;
use super::handlers::{authorized_link, ApiError};
use crate::auth::AuthClaims;
use crate::cache::LinkCache;
use crate::db::visits::{self, Period};

pub struct AnalyticsState {
    pub db: PgPool,
    pub links: Arc<LinkCache>,
    pub aggregator: Option<Arc<AnalyticsAggregator>>,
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

    let entries = visits::recent(&state.db, &short_code, params.period(), limit)
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to get analytics: {}", e)))?;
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

    let db_aggregates = visits::summed(&state.db, &short_code, params.period(), group_by, limit)
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to sum analytics: {}", e)))?;

    // Visits not stored yet count too.
    let combined_aggregates = if let Some(aggregator) = &state.aggregator {
        let in_memory = aggregator.get_in_memory_aggregate(&short_code, group_by);

        use std::collections::HashMap;
        let mut combined: HashMap<String, i64> = HashMap::new();

        for agg in db_aggregates {
            *combined.entry(agg.dimension).or_insert(0) += agg.visit_count;
        }

        for (dimension, count) in in_memory {
            *combined.entry(dimension).or_insert(0) += count;
        }

        let mut result: Vec<AnalyticsAggregate> = combined
            .into_iter()
            .map(|(dimension, visit_count)| AnalyticsAggregate {
                dimension,
                visit_count,
            })
            .collect();

        result.sort_by_key(|aggregate| std::cmp::Reverse(aggregate.visit_count));

        result.truncate(limit as usize);
        result
    } else {
        db_aggregates
    };

    Ok(Json(AnalyticsAggregateResponse {
        total: combined_aggregates.len(),
        aggregates: combined_aggregates,
        clicks: link.clicks,
    }))
}
