-- History only grows.
CREATE FUNCTION forbid_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION '% on % is not allowed', TG_OP, TG_TABLE_NAME;
END
$$;

CREATE TRIGGER url_history_only_grows BEFORE UPDATE OR DELETE ON url_history
    FOR EACH ROW EXECUTE FUNCTION forbid_change();
CREATE TRIGGER url_history_stays BEFORE TRUNCATE ON url_history
    FOR EACH STATEMENT EXECUTE FUNCTION forbid_change();
