//! Analytics API handlers

use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::sync::Arc;

use crate::analytics::{AnalyticsAggregate, AnalyticsAggregator, AnalyticsEntry, AnalyticsGroupBy};

use super::code_param::decode_code_path_param;
use super::handlers::ApiError;
use crate::cache::LinkCache;
use crate::db::visits::{self, Period};

/// State for analytics handlers
pub struct AnalyticsState {
    pub db: PgPool,
    pub links: Arc<LinkCache>,
    pub aggregator: Option<Arc<AnalyticsAggregator>>,
}

#[derive(Debug, Deserialize)]
pub struct AnalyticsQueryParams {
    /// Start time (Unix timestamp)
    pub start_time: Option<i64>,

    /// End time (Unix timestamp)  
    pub end_time: Option<i64>,

    /// Group by dimension
    pub group_by: Option<AnalyticsGroupBy>,

    /// Limit results (default: 100, max: 1000)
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

/// Get analytics for a specific short code
pub async fn get_analytics(
    State(state): State<Arc<AnalyticsState>>,
    Path(encoded_code): Path<String>,
    Query(params): Query<AnalyticsQueryParams>,
) -> Result<Json<AnalyticsResponse>, ApiError> {
    let short_code = decode_code_path_param(&encoded_code)?;

    let limit = params.limit.clamp(1, 1000);

    // Get click count first
    let clicks = match state.links.get(&short_code).await {
        Ok(Some(url)) => url.clicks,
        _ => 0,
    };

    let entries = visits::recent(&state.db, &short_code, params.period(), limit)
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to get analytics: {}", e)))?;
    Ok(Json(AnalyticsResponse {
        total: entries.len(),
        entries,
        clicks,
    }))
}

/// Get aggregated analytics for a specific short code
pub async fn get_analytics_aggregate(
    State(state): State<Arc<AnalyticsState>>,
    Path(encoded_code): Path<String>,
    Query(params): Query<AnalyticsQueryParams>,
) -> Result<Json<AnalyticsAggregateResponse>, ApiError> {
    let short_code = decode_code_path_param(&encoded_code)?;

    let limit = params.limit.clamp(1, 1000);
    let group_by = params.group_by.unwrap_or(AnalyticsGroupBy::Country);

    // Get aggregates from database
    let db_aggregates = visits::summed(&state.db, &short_code, params.period(), group_by, limit)
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to sum analytics: {}", e)))?;

    // If we have an analytics aggregator, get in-memory data for near real-time display
    let combined_aggregates = if let Some(aggregator) = &state.aggregator {
        // Get in-memory aggregates (pending data not yet in DB)
        let in_memory = aggregator.get_in_memory_aggregate(&short_code, group_by);

        // Combine database and in-memory data
        use std::collections::HashMap;
        let mut combined: HashMap<String, i64> = HashMap::new();

        // Add database aggregates
        for agg in db_aggregates {
            *combined.entry(agg.dimension).or_insert(0) += agg.visit_count;
        }

        // Add in-memory aggregates
        for (dimension, count) in in_memory {
            *combined.entry(dimension).or_insert(0) += count;
        }

        // Convert back to Vec
        let mut result: Vec<AnalyticsAggregate> = combined
            .into_iter()
            .map(|(dimension, visit_count)| AnalyticsAggregate {
                dimension,
                visit_count,
            })
            .collect();

        // Sort by visit_count descending
        result.sort_by_key(|aggregate| std::cmp::Reverse(aggregate.visit_count));

        // Apply limit
        result.truncate(limit as usize);
        result
    } else {
        // No aggregator, just return database results
        db_aggregates
    };

    // Get click count
    let clicks = match state.links.get(&short_code).await {
        Ok(Some(url)) => url.clicks,
        _ => 0,
    };

    Ok(Json(AnalyticsAggregateResponse {
        total: combined_aggregates.len(),
        aggregates: combined_aggregates,
        clicks,
    }))
}
