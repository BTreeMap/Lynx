-- A database from before migrations holds all of this already, so every statement accepts what it finds.
CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE TABLE IF NOT EXISTS urls (
    id bigserial PRIMARY KEY,
    short_code text NOT NULL UNIQUE,
    original_url text NOT NULL,
    created_at bigint NOT NULL,
    created_by text,
    clicks bigint NOT NULL DEFAULT 0,
    is_active boolean NOT NULL DEFAULT true
);

CREATE INDEX IF NOT EXISTS idx_short_code ON urls (short_code);
CREATE INDEX IF NOT EXISTS idx_created_by ON urls (created_by);
CREATE INDEX IF NOT EXISTS idx_urls_created_at_id ON urls (created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_urls_created_by_created_at_id ON urls (created_by, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_urls_short_code_trgm ON urls USING gin (short_code gin_trgm_ops);
CREATE INDEX IF NOT EXISTS idx_urls_original_url_trgm ON urls USING gin (lower(original_url) gin_trgm_ops);

CREATE TABLE IF NOT EXISTS url_history (
    id bigserial PRIMARY KEY,
    short_code text NOT NULL,
    historic_url text NOT NULL,
    changed_at bigint NOT NULL,
    changed_by text
);

CREATE INDEX IF NOT EXISTS idx_url_history_short_code ON url_history (short_code, changed_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS users (
    user_id text NOT NULL,
    auth_method text NOT NULL,
    email text,
    created_at bigint NOT NULL,
    updated_at bigint NOT NULL,
    PRIMARY KEY (user_id, auth_method)
);

CREATE TABLE IF NOT EXISTS admin_users (
    user_id text NOT NULL,
    auth_method text NOT NULL,
    promoted_at bigint NOT NULL,
    PRIMARY KEY (user_id, auth_method)
);

CREATE TABLE IF NOT EXISTS analytics (
    id bigserial PRIMARY KEY,
    short_code text NOT NULL,
    time_bucket bigint NOT NULL,
    country_code text,
    region text,
    city text,
    asn bigint,
    ip_version integer NOT NULL,
    visit_count bigint NOT NULL DEFAULT 0,
    created_at bigint NOT NULL,
    updated_at bigint NOT NULL,
    UNIQUE (short_code, time_bucket, country_code, region, city, asn, ip_version)
);

CREATE INDEX IF NOT EXISTS idx_analytics_short_code ON analytics (short_code);
CREATE INDEX IF NOT EXISTS idx_analytics_short_code_time ON analytics (short_code, time_bucket DESC);
CREATE INDEX IF NOT EXISTS idx_analytics_time_bucket ON analytics (time_bucket DESC);

CREATE OR REPLACE FUNCTION prevent_urls_delete() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'DELETE operations are not allowed on the urls table. Use deactivation instead.';
END
$$;

CREATE OR REPLACE FUNCTION prevent_urls_truncate() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'TRUNCATE operations are not allowed on the urls table. Use deactivation instead.';
END
$$;

CREATE OR REPLACE TRIGGER prevent_urls_delete_trigger BEFORE DELETE ON urls
    FOR EACH ROW EXECUTE FUNCTION prevent_urls_delete();
CREATE OR REPLACE TRIGGER prevent_urls_truncate_trigger BEFORE TRUNCATE ON urls
    FOR EACH STATEMENT EXECUTE FUNCTION prevent_urls_truncate();

REVOKE DELETE ON urls FROM PUBLIC, CURRENT_USER;
