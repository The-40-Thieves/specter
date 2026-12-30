// Requires a disposable, local PostgreSQL database dedicated to this test.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { Client } = require("pg");
const { publish } = require("./publish.cjs");
const { rustConstantFallback } = require("./rust-constants.cjs");

test("missing Rust constants are recovered without duplicates", () => {
  const lookup = rustConstantFallback([
    { path: "mod.rs", line_no: 9, kind: "constant", scope: "Stage" },
  ]);
  const line = "    pub const ALL_CANONICAL: [Stage; 7] = [";
  assert.equal(lookup("mod.rs", 9, line), undefined);
  assert.equal(lookup("other.rs", 9, line), "ALL_CANONICAL");
  assert.equal(
    lookup("mod.rs", 1, "pub(crate) const LIMIT: usize = 3;"),
    "LIMIT",
  );
  assert.equal(lookup("mod.rs", 2, "const fn limit() {}"), undefined);
  assert.equal(lookup("mod.rs", 3, "// const LIMIT: u16 = 2;"), undefined);
});

function fixture(letter) {
  const path = "example.ts",
    content = "export const name = 'café';";
  return {
    repository: "example/repo",
    revision: letter.repeat(40),
    files: [
      {
        path,
        blob_oid: "0".repeat(40),
        language: "TypeScript",
        content,
        line_count: 1,
      },
    ],
    chunks: [{ path, first_line: 1, last_line: 1, body: content }],
    symbols: [{ path, kind: "constant", name: "name", line_no: 1, scope: "" }],
    edges: [],
  };
}

test("main snapshots survive retries, delayed jobs, reverts and incomplete writes", async () => {
  const url = new URL(process.env.INDEX_TEST_DATABASE_URL);
  assert.equal(url.hostname, "127.0.0.1");
  assert.equal(url.pathname, "/index_test");
  const client = new Client({ connectionString: url.href });
  await client.connect();
  const query = client.query.bind(client);
  const latest = async () =>
    (await query("SELECT revision FROM code_index.latest")).rows[0].revision;
  try {
    for (const script of ["schema.sql", "enable-sync.sql"])
      await query(readFileSync(join(__dirname, script), "utf8"));
    await query("SET ROLE specter_index_writer");
    const newer = fixture("b"),
      older = fixture("a");
    assert.equal((await publish(client, newer, 2)).inserted, true);
    await publish(client, older, 1);
    assert.equal(await latest(), newer.revision);
    assert.equal((await publish(client, older, 1)).inserted, false);
    assert.equal(await latest(), newer.revision);
    const bad = fixture("c");
    bad.edges.push({
      src: "example.ts",
      dst: "missing.ts",
      relation: "imports",
      line_no: 1,
    });
    await assert.rejects(publish(client, bad, 3), { code: "23503" });
    await assert.rejects(publish(client, fixture("d"), 2), /Run number/);
    assert.equal(
      (await query("SELECT count(*)::int AS n FROM code_index.snapshots"))
        .rows[0].n,
      2,
    );
    await publish(client, older, 3);
    assert.equal(await latest(), older.revision);
    assert.equal(
      (await query("SELECT count(*)::int AS n FROM code_index.files")).rows[0]
        .n,
      2,
    );
    await assert.rejects(query("DELETE FROM code_index.files WHERE false"), {
      code: "42501",
    });
    await assert.rejects(
      query("UPDATE code_index.pushes SET revision = revision WHERE false"),
      { code: "42501" },
    );
  } finally {
    await client.end();
  }
});
