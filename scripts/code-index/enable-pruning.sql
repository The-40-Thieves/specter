-- Apply as the index owner after enable-sync.sql. Installation deletes no data.
BEGIN;
CREATE OR REPLACE FUNCTION code_index.prune_snapshots()
RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, pg_temp
AS $prune$
DECLARE
  expired text[];
  removed integer;
BEGIN
  -- Share the publisher's transaction lock, including for maintenance calls.
  PERFORM pg_advisory_xact_lock('code_index.snapshots'::regclass::oid::bigint);

  -- Match latest's order, counting a reverted revision only once. Snapshots
  -- imported before GitHub sync have no run and age out first.
  expired := ARRAY(
    SELECT s.revision
    FROM code_index.snapshots s LEFT JOIN code_index.pushes p USING (revision)
    WHERE s.repository = 'The-40-Thieves/specter'
    GROUP BY s.revision
    ORDER BY max(p.run_number) DESC NULLS LAST, s.indexed_at DESC, s.revision
    OFFSET 5
  );
  IF cardinality(expired) = 0 THEN
    RETURN 0;
  END IF;
  IF EXISTS (SELECT FROM code_index.latest WHERE revision = ANY(expired)) THEN
    RAISE EXCEPTION 'Refusing to prune the live code index';
  END IF;

  -- Delete dependents before parents without granting DELETE to the writer.
  DELETE FROM code_index.edges WHERE revision = ANY(expired);
  DELETE FROM code_index.symbols WHERE revision = ANY(expired);
  DELETE FROM code_index.chunks WHERE revision = ANY(expired);
  DELETE FROM code_index.files WHERE revision = ANY(expired);
  DELETE FROM code_index.pushes WHERE revision = ANY(expired);
  DELETE FROM code_index.snapshots WHERE revision = ANY(expired);
  GET DIAGNOSTICS removed = ROW_COUNT;
  RETURN removed;
END;
$prune$;
REVOKE ALL ON FUNCTION code_index.prune_snapshots() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION code_index.prune_snapshots() TO specter_index_writer;
COMMIT;
