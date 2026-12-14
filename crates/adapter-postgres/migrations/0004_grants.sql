-- The bot reads the catalog and nothing else.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'wowbot_bot') THEN
        GRANT USAGE ON SCHEMA catalog TO wowbot_bot;
        GRANT SELECT ON ALL TABLES IN SCHEMA catalog TO wowbot_bot;
        ALTER DEFAULT PRIVILEGES IN SCHEMA catalog GRANT SELECT ON TABLES TO wowbot_bot;
    END IF;
END
$$;

REVOKE ALL ON SCHEMA staging, meta FROM PUBLIC;
