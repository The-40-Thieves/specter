// Exercise the installed stdio transport, including the interactive score pane.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { resolve } from "node:path";
import { createInterface } from "node:readline";

const binary = resolve(process.argv[2] ?? "target/debug/specter");
const env = { ...process.env, SPECTER_ALLOWED_WORKSPACES: process.cwd() };
delete env.DATABASE_URL;
delete env.DATABASE_ADMIN_URL;
const cli = JSON.parse(
  execFileSync(binary, ["scan", ".", "--format", "json"], {
    env,
    maxBuffer: 16 * 1024 * 1024,
    timeout: 60000,
  }),
);
assert.ok(cli.metrics.files_scanned > 0, "Expected a nonempty checkout");
assert.ok(
  cli.metrics.maintenance_evidence,
  "Rebuild the CLI with evidence scoring",
);

const server = spawn(binary, ["mcp"], {
  env,
  stdio: ["pipe", "pipe", "inherit"],
  timeout: 60000,
});
const lines = createInterface({ input: server.stdout })[Symbol.asyncIterator]();
let nextId = 0;

function send(method, params, id) {
  server.stdin.write(
    JSON.stringify({ jsonrpc: "2.0", method, params, id }) + "\n",
  );
}

async function request(method, params) {
  const id = ++nextId;
  send(method, params, id);
  for (;;) {
    const line = await lines.next();
    assert.ok(!line.done, `MCP exited while waiting for ${method}`);
    const message = JSON.parse(line.value);
    if (message.id === undefined) continue; // Server notification.
    assert.equal(message.id, id);
    assert.ok(!message.error, message.error?.message);
    return message.result;
  }
}

try {
  await request("initialize", {
    protocolVersion: "2025-11-25",
    capabilities: {},
    clientInfo: { name: "specter-score-parity", version: "1" },
  });
  send("notifications/initialized", {});
  for (const name of ["specter_scan_repo", "specter_open_score_pane"]) {
    const result = await request("tools/call", {
      name,
      arguments: { path: "." },
    });
    assert.ok(!result.isError, `${name} returned a tool error`);
    const report = result.structuredContent;
    assert.ok(
      report?.metrics?.maintenance_evidence,
      `Restart stale ${name} server`,
    );
    for (const key of [
      "repo_path",
      "overall_score",
      "dimensions",
      "metrics",
      "nist_grade",
      "findings",
    ]) {
      assert.deepEqual(
        report[key],
        cli[key],
        `${name} differs from CLI on ${key}`,
      );
    }
    assert.ok(
      result.content[0].text.includes(`${cli.overall_score.toFixed(1)}/100`),
    );
    console.log(
      `${name} matches CLI: ${report.overall_score}/100 (${report.metrics.files_scanned} files)`,
    );
  }
} finally {
  server.stdin.end();
  server.kill();
}
