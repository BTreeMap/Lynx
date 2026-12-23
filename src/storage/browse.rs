use sqlx::{Database, Encode, QueryBuilder, Type};

use super::SearchParams;

/// Links picked by filters alone, newest first: a search without text. One
/// statement serves both databases, and `created_at, id` order comes from an
/// index with or without an owner.
pub(super) fn browse<DB>(params: &SearchParams, owner: Option<&str>) -> QueryBuilder<DB>
where
    DB: Database,
    String: for<'q> Encode<'q, DB> + Type<DB>,
    i64: for<'q> Encode<'q, DB> + Type<DB>,
    bool: for<'q> Encode<'q, DB> + Type<DB>,
{
    let mut query = QueryBuilder::new(
        "SELECT id, short_code, original_url, created_at, created_by, clicks, is_active FROM urls WHERE TRUE",
    );
    match owner {
        Some("__null__") => {
            query.push(" AND created_by IS NULL");
        }
        Some(owner) => {
            query.push(" AND created_by = ").push_bind(owner.to_owned());
        }
        None => {}
    }
    if let Some(from) = params.created_from {
        query.push(" AND created_at >= ").push_bind(from);
    }
    if let Some(to) = params.created_to {
        query.push(" AND created_at < ").push_bind(to);
    }
    if let Some(active) = params.is_active {
        query.push(" AND is_active = ").push_bind(active);
    }
    if let Some((created_at, id)) = params.cursor {
        query
            .push(" AND (created_at, id) < (")
            .push_bind(created_at);
        query.push(", ").push_bind(id).push(")");
    }
    query
        .push(" ORDER BY created_at DESC, id DESC LIMIT ")
        .push_bind(params.limit + 1);
    query
}
