-- The bot needs CONNECT on the database itself. Stock Postgres grants that to
-- PUBLIC, but CloudNativePG's bootstrap revokes it, so grant it explicitly.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'wowbot_bot') THEN
        EXECUTE format('GRANT CONNECT ON DATABASE %I TO wowbot_bot', current_database());
    END IF;
END
$$;
