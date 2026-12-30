-- Creates the unprivileged application role used by Specter API & MCP servers.
-- It MUST NOT be a superuser and MUST NOT have BYPASSRLS so PostgreSQL enforces
-- FORCE ROW LEVEL SECURITY on every tenant-scoped table across Docker, Neon, and Supabase.
\set ON_ERROR_STOP on
SELECT NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'specter_app') AS create_app \gset
\if :create_app
    \getenv app_pw SPECTER_APP_PASSWORD
    CREATE ROLE specter_app WITH
      LOGIN
      NOSUPERUSER
      NOCREATEDB
      NOCREATEROLE
      NOINHERIT
      NOBYPASSRLS
      PASSWORD :'app_pw';
    \unset app_pw
\endif

GRANT USAGE ON SCHEMA public TO specter_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO specter_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT USAGE, SELECT ON SEQUENCES TO specter_app;
