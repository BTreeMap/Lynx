-- The unique key on short_code and idx_urls_created_by_created_at_id begin with the same columns.
DROP INDEX idx_short_code, idx_created_by;
