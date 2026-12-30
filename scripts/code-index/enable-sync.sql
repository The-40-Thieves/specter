-- Apply once as the index owner. Existing snapshots remain readable.
-- A rerun has the same workflow run number. Concurrent jobs can finish in any order.
CREATE TABLE code_index.pushes (
  run_number bigint PRIMARY KEY CHECK (run_number > 0),
  revision text NOT NULL REFERENCES code_index.snapshots(revision),
  synced_at timestamptz NOT NULL DEFAULT now()
);

CREATE OR REPLACE VIEW code_index.latest AS
  SELECT s.revision, s.repository, s.indexed_at
  FROM code_index.snapshots AS s
  LEFT JOIN code_index.pushes AS p USING (revision)
  ORDER BY p.run_number DESC NULLS LAST, s.indexed_at DESC, s.revision
  LIMIT 1;

COMMENT ON VIEW code_index.latest IS
  'Newest successful main workflow by run number. Historical snapshots remain available by revision.';

-- Supply a login credential separately through the deployment secret store.
CREATE ROLE specter_index_writer NOLOGIN NOINHERIT;
GRANT USAGE ON SCHEMA code_index TO specter_index_writer;
GRANT SELECT, INSERT ON code_index.snapshots, code_index.files, code_index.chunks,
  code_index.symbols, code_index.edges, code_index.pushes TO specter_index_writer;
GRANT SELECT ON code_index.latest TO specter_index_writer;
