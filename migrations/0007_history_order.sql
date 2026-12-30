-- A link's history is read by id: ids follow the order in which its destinations changed, seconds may not.
CREATE INDEX idx_url_history_short_code_id ON url_history (short_code, id DESC);
DROP INDEX idx_url_history_short_code;
