-- Creates the unprivileged application role used by Specter API & MCP servers.
-- It MUST NOT be a superuser and MUST NOT have BYPASSRLS so PostgreSQL enforces
-- FORCE ROW LEVEL SECURITY on every tenant-scoped table across Docker, Neon, and Supabase.
DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'specter_app') THEN
    CREATE ROLE specter_app WITH
      LOGIN
      NOSUPERUSER
      NOCREATEDB
      NOCREATEROLE
      NOINHERIT
      NOBYPASSRLS
      PASSWORD 'specter_dev_app_pw';
  END IF;
END
$$;

GRANT USAGE ON SCHEMA public TO specter_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO specter_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT USAGE, SELECT ON SEQUENCES TO specter_app;
