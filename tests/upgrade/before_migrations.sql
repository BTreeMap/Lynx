CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public;

CREATE FUNCTION public.prevent_urls_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                RAISE EXCEPTION 'DELETE operations are not allowed on the urls table. Use deactivation instead.';
                RETURN NULL;
            END;
            $$;

CREATE FUNCTION public.prevent_urls_truncate() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
            BEGIN
                RAISE EXCEPTION 'TRUNCATE operations are not allowed on the urls table. Use deactivation instead.';
                RETURN NULL;
            END;
            $$;

CREATE TABLE public.admin_users (
    user_id text NOT NULL,
    auth_method text NOT NULL,
    promoted_at bigint NOT NULL
);

CREATE TABLE public.analytics (
    id bigint NOT NULL,
    short_code text NOT NULL,
    time_bucket bigint NOT NULL,
    country_code text,
    region text,
    city text,
    asn bigint,
    ip_version integer NOT NULL,
    visit_count bigint DEFAULT 0 NOT NULL,
    created_at bigint NOT NULL,
    updated_at bigint NOT NULL
);

CREATE SEQUENCE public.analytics_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.analytics_id_seq OWNED BY public.analytics.id;

CREATE TABLE public.url_history (
    id bigint NOT NULL,
    short_code text NOT NULL,
    historic_url text NOT NULL,
    changed_at bigint NOT NULL,
    changed_by text
);

CREATE SEQUENCE public.url_history_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.url_history_id_seq OWNED BY public.url_history.id;

CREATE TABLE public.urls (
    id bigint NOT NULL,
    short_code text NOT NULL,
    original_url text NOT NULL,
    created_at bigint NOT NULL,
    created_by text,
    clicks bigint DEFAULT 0 NOT NULL,
    is_active boolean DEFAULT true NOT NULL
);

CREATE SEQUENCE public.urls_id_seq
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE public.urls_id_seq OWNED BY public.urls.id;

CREATE TABLE public.users (
    user_id text NOT NULL,
    auth_method text NOT NULL,
    email text,
    created_at bigint NOT NULL,
    updated_at bigint NOT NULL
);

ALTER TABLE ONLY public.analytics ALTER COLUMN id SET DEFAULT nextval('public.analytics_id_seq'::regclass);

ALTER TABLE ONLY public.url_history ALTER COLUMN id SET DEFAULT nextval('public.url_history_id_seq'::regclass);

ALTER TABLE ONLY public.urls ALTER COLUMN id SET DEFAULT nextval('public.urls_id_seq'::regclass);

INSERT INTO public.admin_users VALUES ('53810659-6c0e-4b7d-9a52-1f83d6e0c4b7', 'cloudflare', 1761000000);
INSERT INTO public.admin_users VALUES ('never-signed-in', 'oauth', 1762000000);

INSERT INTO public.analytics VALUES (1, 'docs', 1760000400, 'CA', 'Ontario', 'Toronto', 812, 4, 5, 1760000400, 1760000400);
INSERT INTO public.analytics VALUES (2, 'docs', 1760000400, 'CA', 'Ontario', NULL, 812, 4, 2, 1760000400, 1760000400);
INSERT INTO public.analytics VALUES (3, 'docs', 1760000400, 'CA', 'Ontario', NULL, 812, 4, 3, 1760000460, 1760000460);
INSERT INTO public.analytics VALUES (4, 'docs', 1760000400, NULL, NULL, NULL, NULL, 6, 1, 1760000400, 1760000400);
INSERT INTO public.analytics VALUES (5, 'docs', 1760000400, NULL, NULL, NULL, NULL, 6, 1, 1760000460, 1760000460);
INSERT INTO public.analytics VALUES (6, 'off', 1760004000, 'FI', '<dropped>', '<dropped>', NULL, 4, 7, 1760004000, 1760004000);

INSERT INTO public.url_history VALUES (1, 'docs', 'https://example.com/docs', 1760000101, '00000000-0000-0000-0000-000000000000');
INSERT INTO public.url_history VALUES (2, 'docs', 'https://example.com/docs/2', 1760000102, '00000000-0000-0000-0000-000000000000');

INSERT INTO public.urls VALUES (3, 'café / 50%', 'https://example.com/cafe', 1760000003, '00000000-0000-0000-0000-000000000000', 0, true);
INSERT INTO public.urls VALUES (2, 'Docs', 'https://example.com/Docs/Upper', 1760000002, '53810659-6c0e-4b7d-9a52-1f83d6e0c4b7', 0, true);
INSERT INTO public.urls VALUES (1, 'docs', 'https://example.com/docs/3', 1760000001, '53810659-6c0e-4b7d-9a52-1f83d6e0c4b7', 3, true);
INSERT INTO public.urls VALUES (4, 'off', 'https://example.com/off', 1760000004, NULL, 0, false);

INSERT INTO public.users VALUES ('53810659-6c0e-4b7d-9a52-1f83d6e0c4b7', 'cloudflare', 'you@example.com', 1760000000, 1766000000);
INSERT INTO public.users VALUES ('9c41e07b-5d2f-4a86-b1c3-7e0f4d9a2b69', 'cloudflare', 'ann@example.com', 1760000001, 1766000001);
INSERT INTO public.users VALUES ('9c41e07b-5d2f-4a86-b1c3-7e0f4d9a2b69', 'oauth', NULL, 1760000002, 1766000002);

SELECT pg_catalog.setval('public.analytics_id_seq', 6, true);

SELECT pg_catalog.setval('public.url_history_id_seq', 2, true);

SELECT pg_catalog.setval('public.urls_id_seq', 4, true);

ALTER TABLE ONLY public.admin_users
    ADD CONSTRAINT admin_users_pkey PRIMARY KEY (user_id, auth_method);

ALTER TABLE ONLY public.analytics
    ADD CONSTRAINT analytics_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.analytics
    ADD CONSTRAINT analytics_short_code_time_bucket_country_code_region_city_a_key UNIQUE (short_code, time_bucket, country_code, region, city, asn, ip_version);

ALTER TABLE ONLY public.url_history
    ADD CONSTRAINT url_history_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.urls
    ADD CONSTRAINT urls_pkey PRIMARY KEY (id);

ALTER TABLE ONLY public.urls
    ADD CONSTRAINT urls_short_code_key UNIQUE (short_code);

ALTER TABLE ONLY public.users
    ADD CONSTRAINT users_pkey PRIMARY KEY (user_id, auth_method);

CREATE INDEX idx_analytics_short_code ON public.analytics USING btree (short_code);

CREATE INDEX idx_analytics_short_code_time ON public.analytics USING btree (short_code, time_bucket DESC);

CREATE INDEX idx_analytics_time_bucket ON public.analytics USING btree (time_bucket DESC);

CREATE INDEX idx_created_by ON public.urls USING btree (created_by);

CREATE INDEX idx_short_code ON public.urls USING btree (short_code);

CREATE INDEX idx_url_history_short_code ON public.url_history USING btree (short_code, changed_at DESC, id DESC);

CREATE INDEX idx_urls_created_at_id ON public.urls USING btree (created_at DESC, id DESC);

CREATE INDEX idx_urls_created_by_created_at_id ON public.urls USING btree (created_by, created_at DESC, id DESC);

CREATE INDEX idx_urls_original_url_trgm ON public.urls USING gin (lower(original_url) public.gin_trgm_ops);

CREATE INDEX idx_urls_short_code_trgm ON public.urls USING gin (short_code public.gin_trgm_ops);

CREATE TRIGGER prevent_urls_delete_trigger BEFORE DELETE ON public.urls FOR EACH ROW EXECUTE FUNCTION public.prevent_urls_delete();

CREATE TRIGGER prevent_urls_truncate_trigger BEFORE TRUNCATE ON public.urls FOR EACH STATEMENT EXECUTE FUNCTION public.prevent_urls_truncate();

