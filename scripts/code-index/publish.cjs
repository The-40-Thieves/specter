// Publish one verified revision, then advance the main-branch pointer atomically.
const { createHash } = require("node:crypto");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { Client } = require("pg");

async function insertRows(query, snapshot) {
  const batch = (sql, rows) =>
    query(sql, [snapshot.revision, JSON.stringify(rows)]);
  await batch(
    `INSERT INTO code_index.files (revision,path,blob_oid,language,content,line_count)
     SELECT $1,x.* FROM jsonb_to_recordset($2::jsonb)
     AS x(path text,blob_oid text,language text,content text,line_count int)`,
    snapshot.files,
  );
  await batch(
    `INSERT INTO code_index.chunks (revision,path,first_line,last_line,body)
     SELECT $1,x.* FROM jsonb_to_recordset($2::jsonb)
     AS x(path text,first_line int,last_line int,body text)`,
    snapshot.chunks,
  );
  await batch(
    `INSERT INTO code_index.symbols (revision,path,name,kind,scope,line_no)
     SELECT $1,x.* FROM jsonb_to_recordset($2::jsonb)
     AS x(path text,name text,kind text,scope text,line_no int)`,
    snapshot.symbols,
  );
  await batch(
    `INSERT INTO code_index.edges (revision,src,dst,relation,line_no)
     SELECT $1,x.* FROM jsonb_to_recordset($2::jsonb)
     AS x(src text,dst text,relation text,line_no int)`,
    snapshot.edges,
  );
}

async function verify(query, snapshot, inserted) {
  const { rows } = await query(
    `SELECT path,blob_oid,encode(sha256(convert_to(content,'UTF8')),'hex') AS digest
     FROM code_index.files WHERE revision=$1`,
    [snapshot.revision],
  );
  const expected = new Map(snapshot.files.map((f) => [f.path, f]));
  assert.ok(rows.length > 0 && rows.length === snapshot.files.length);
  for (const row of rows) {
    const file = expected.get(row.path);
    assert.equal(row.blob_oid, file.blob_oid);
    assert.equal(
      row.digest,
      createHash("sha256").update(file.content).digest("hex"),
    );
  }
  const {
    rows: [counts],
  } = await query(
    `SELECT (SELECT count(*) FROM code_index.chunks WHERE revision=$1) AS chunks,
             (SELECT count(*) FROM code_index.symbols WHERE revision=$1) AS symbols,
             (SELECT count(*) FROM code_index.edges WHERE revision=$1) AS edges`,
    [snapshot.revision],
  );
  // Parser versions can change between retries. Existing revisions are immutable.
  if (inserted) {
    for (const [key, value] of Object.entries(counts))
      assert.equal(Number(value), snapshot[key].length);
  }
  return { files: rows.length, ...counts };
}

async function publish(client, snapshot, runNumber) {
  const { revision, repository } = snapshot;
  const query = client.query.bind(client);
  await query("BEGIN");
  try {
    await query("SET LOCAL statement_timeout = '60s'");
    // Serialize before reusing a snapshot that another run could prune.
    await query(
      "SELECT pg_advisory_xact_lock('code_index.snapshots'::regclass::oid::bigint)",
    );
    const added = await query(
      "INSERT INTO code_index.snapshots(revision,repository) VALUES ($1,$2) ON CONFLICT DO NOTHING",
      [revision, repository],
    );
    if (added.rowCount) await insertRows(query, snapshot);
    const counts = await verify(query, snapshot, added.rowCount);
    await query(
      "INSERT INTO code_index.pushes(run_number,revision) VALUES ($1,$2) ON CONFLICT DO NOTHING",
      [runNumber, revision],
    );
    const {
      rows: [push],
    } = await query(
      "SELECT revision FROM code_index.pushes WHERE run_number=$1",
      [runNumber],
    );
    assert.equal(
      push.revision,
      revision,
      "Run number already belongs to another revision",
    );
    const {
      rows: [{ pruned }],
    } = await query("SELECT code_index.prune_snapshots() AS pruned");
    await query("COMMIT");
    return {
      revision,
      runNumber,
      inserted: !!added.rowCount,
      ...counts,
      pruned,
    };
  } catch (err) {
    await query("ROLLBACK").catch(() => {});
    throw err;
  }
}

async function main() {
  const snapshot = JSON.parse(readFileSync(process.argv[2], "utf8"));
  const {
    GITHUB_SHA,
    GITHUB_RUN_NUMBER,
    GITHUB_REPOSITORY,
    GITHUB_REF,
    NEON_INDEX_DATABASE_URL,
  } = process.env;
  assert.equal(GITHUB_REPOSITORY, "The-40-Thieves/specter");
  assert.equal(GITHUB_REF, "refs/heads/main");
  assert.equal(snapshot.repository, GITHUB_REPOSITORY);
  assert.equal(snapshot.revision, GITHUB_SHA);
  assert.match(GITHUB_RUN_NUMBER, /^[1-9][0-9]*$/);
  assert.ok(
    NEON_INDEX_DATABASE_URL,
    "Missing main-branch Neon environment secret",
  );
  const url = new URL(NEON_INDEX_DATABASE_URL);
  assert.equal(url.username, "specter_index_writer");
  assert.equal(url.pathname, "/specter_code");
  assert.ok(
    url.hostname.endsWith(".neon.tech") && !url.hostname.includes("-pooler."),
  );
  assert.equal(url.searchParams.get("sslmode"), "verify-full");
  const client = new Client({
    connectionString: NEON_INDEX_DATABASE_URL,
    connectionTimeoutMillis: 30000,
  });
  await client.connect();
  try {
    console.log(
      "Verified Neon index",
      await publish(client, snapshot, GITHUB_RUN_NUMBER),
    );
  } finally {
    await client.end();
  }
}

module.exports = { publish };
if (require.main === module)
  main().catch((err) => {
    // Never print connection options, source payloads or query parameters.
    console.error(
      "Neon index publication failed",
      err.code || err.name,
      err.message
        .replace(/postgres(?:ql)?:\/\/\S+/gi, "[redacted]")
        .slice(0, 200),
    );
    process.exitCode = 1;
  });
