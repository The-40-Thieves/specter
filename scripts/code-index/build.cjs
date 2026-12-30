// Build from committed blobs. This step does not have access to database credentials.
const { execFileSync } = require("node:child_process");
const { rustConstantFallback } = require("./rust-constants.cjs");
const { readFileSync, writeFileSync } = require("node:fs");
const assert = require("node:assert/strict");
const path = require("node:path").posix;
const output = process.argv[2];
assert.ok(output, "Expected a destination for the JSON snapshot");
const run = (bin, args, input) =>
  execFileSync(bin, args, {
    input,
    maxBuffer: 32 * 1024 * 1024,
    windowsHide: true,
  });
const git = (...args) => run("git", args).toString("utf8").trim();
const revision = git("rev-parse", "HEAD");
const repository = "The-40-Thieves/specter";
if (process.env.GITHUB_ACTIONS) assert.equal(revision, process.env.GITHUB_SHA);
assert.match(
  git("remote", "get-url", "origin"),
  /github\.com[:/]The-40-Thieves\/specter(?:\.git)?$/i,
);
assert.equal(git("status", "--porcelain", "--untracked-files=no"), "");
const entries = run("git", ["ls-tree", "-rz", "HEAD"])
  .toString()
  .split("\0")
  .filter(Boolean)
  .map((row) => {
    const [meta, file, extra] = row.split("\t");
    assert.equal(extra, undefined, "Tab in path");
    assert.match(meta, /^100(644|755) blob [a-f0-9]{40}$/);
    assert.ok(
      file &&
        path.normalize(file) === file &&
        !file.startsWith("-") &&
        !path.isAbsolute(file) &&
        !file.split("/").includes("..") &&
        !/[\r\n]/.test(file) &&
        !file.includes("\\"),
    );
    assert.doesNotMatch(
      file,
      /(^|\/)(\.env(?!\.example$)|.*\.(pem|key|p12)$)/i,
    );
    return { path: file, blob_oid: meta.split(" ")[2] };
  });
const input = entries.map((f) => f.blob_oid + "\n").join("");
const data = run("git", ["cat-file", "--batch"], input);
let offset = 0;
const langs = {
  rs: "Rust",
  ts: "TypeScript",
  tsx: "TSX",
  sql: "SQL",
  md: "Markdown",
  json: "JSON",
  toml: "TOML",
  mjs: "JavaScript",
  cjs: "JavaScript",
  js: "JavaScript",
  ps1: "PowerShell",
  css: "CSS",
  yml: "YAML",
  yaml: "YAML",
  html: "HTML",
  rego: "Rego",
  sh: "Shell",
};
const files = new Map();
const chunks = [];
for (const file of entries) {
  const eol = data.indexOf(10, offset);
  const [oid, type, bytes] = data.subarray(offset, eol).toString().split(" ");
  assert.equal(oid, file.blob_oid);
  assert.equal(type, "blob");
  const blob = data.subarray(eol + 1, eol + 1 + Number(bytes));
  offset = eol + 2 + blob.length;
  const content = blob.toString("utf8");
  assert.ok(!content.includes("\0") && Buffer.from(content).equals(blob));
  // Ensure tags refer to the same source as the Git objects.
  assert.ok(
    readFileSync(file.path, "utf8").replaceAll("\r\n", "\n") ===
      content.replaceAll("\r\n", "\n"),
    "Working copy differs from Git: " + file.path,
  );
  const lines = content.split("\n");
  if (lines.at(-1) === "") lines.pop();
  Object.assign(file, {
    content,
    line_count: lines.length,
    language: langs[path.extname(file.path).slice(1)] || "Text",
  });
  files.set(file.path, file);
  for (let i = 0; i < lines.length; i += 40) {
    const part = lines.slice(i, i + 40);
    chunks.push({
      path: file.path,
      first_line: i + 1,
      last_line: i + part.length,
      body: part.join("\n"),
    });
  }
}

const symbols = new Map(),
  edges = new Map();
function tag(file, name, kind, line_no, scope = "") {
  if (
    !name ||
    !Number.isInteger(line_no) ||
    line_no < 1 ||
    line_no > files.get(file)?.line_count
  )
    return;
  const record = { path: file, name, kind, line_no, scope };
  symbols.set(JSON.stringify(record), record);
}

function link(src, dst, relation, line_no) {
  if (src === dst || !files.has(dst)) return;
  const record = { src, dst, relation, line_no };
  edges.set(JSON.stringify(record), record);
}

const rust = entries.filter((f) => f.language === "Rust").map((f) => f.path);
const rustTags = run(
  "ctags",
  [
    "--options=NONE",
    "--output-format=json",
    "--fields=+nK",
    "-f",
    "-",
    "-L",
    "-",
  ],
  rust.join("\n") + "\n",
).toString();
for (const row of rustTags.trim().split("\n")) {
  const t = JSON.parse(row);
  const file = t.path.replaceAll("\\", "/");
  assert.ok(files.has(file));
  tag(file, t.name, t.kind, t.line, t.scope);
}
const missingConstant = rustConstantFallback(symbols.values());

const ts = require(require.resolve("typescript", { paths: [process.cwd()] }));
function web(file) {
  const src = ts.createSourceFile(
    file.path,
    file.content,
    ts.ScriptTarget.Latest,
    true,
  );
  const line = (n) =>
    src.getLineAndCharacterOfPosition(n.getStart(src)).line + 1;
  function visit(n) {
    if (
      (ts.isFunctionDeclaration(n) ||
        ts.isInterfaceDeclaration(n) ||
        ts.isClassDeclaration(n) ||
        ts.isTypeAliasDeclaration(n) ||
        ts.isEnumDeclaration(n) ||
        ts.isMethodDeclaration(n) ||
        (ts.isVariableDeclaration(n) &&
          ts.isSourceFile(n.parent.parent.parent))) &&
      n.name &&
      ts.isIdentifier(n.name)
    )
      tag(
        file.path,
        n.name.text,
        ts.SyntaxKind[n.kind],
        line(n),
        n.parent?.name?.text,
      );
    if (
      (ts.isImportDeclaration(n) || ts.isExportDeclaration(n)) &&
      n.moduleSpecifier
    ) {
      const spec = n.moduleSpecifier.text;
      if (spec.startsWith(".") || spec.startsWith("@/")) {
        const base = spec.startsWith("@/")
          ? path.join("apps/web/src", spec.slice(2))
          : path.join(path.dirname(file.path), spec);
        const stem = base.replace(/\.js$/, "");
        for (const suffix of ["", ".ts", ".tsx", "/index.ts", "/index.tsx"])
          link(file.path, stem + suffix, "imports", line(n));
      }
    }
    ts.forEachChild(n, visit);
  }
  visit(src);
}

for (const file of entries) {
  const src = file.path,
    dir = path.dirname(src);
  if (["TSX", "JavaScript", "TypeScript"].includes(file.language)) web(file);
  file.content.split("\n").forEach((line, index) => {
    const num = index + 1;
    if (file.language === "Rust") {
      const constant = missingConstant(src, num, line);
      if (constant) tag(src, constant, "constant", num);
      const mod = line.match(/^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+);/);
      if (mod) {
        const base = /\/(mod|main|lib)\.rs$/.test(src) ? dir : src.slice(0, -3);
        link(src, base + "/" + mod[1] + ".rs", "declares_module", num);
        link(src, base + "/" + mod[1] + "/mod.rs", "declares_module", num);
      }
      const use = line.match(
        /^\s*(?:pub\s+)?use\s+(crate|super|specter_\w+)::(\w*)/,
      );
      if (use && !(use[1] === "super" && !use[2])) {
        const root =
          use[1] === "crate"
            ? src.split("/").slice(0, 2).join("/") + "/src"
            : use[1] === "super"
              ? dir
              : "crates/" + use[1].replaceAll("_", "-") + "/src";
        const choices = [
          root + "/" + use[2] + ".rs",
          root + "/" + use[2] + "/mod.rs",
          root + "/lib.rs",
          root + "/mod.rs",
          root + "/main.rs",
        ];
        const dest = choices.find((p) => files.has(p));
        if (dest) link(src, dest, "imports", num);
      }
      const wire = line.match(/^\s+(\w+) \{$/);
      if (
        wire &&
        src.endsWith("/domain.rs") &&
        file.content.split("\n")[index - 2]?.trim() === "wire_enum! {"
      )
        tag(src, wire[1], "enum", num);
    }
    if (file.language === "Markdown") {
      for (const m of line.matchAll(/\]\(([^:)#\s]+)(?:#[^)]*)?\)/g))
        link(src, path.join(dir, m[1]), "links", num);
    }
    if (file.language === "SQL") {
      const match = line.match(
        /^\s*CREATE\s+(?:OR REPLACE\s+)?(TABLE|FUNCTION|VIEW|TYPE|INDEX|POLICY)\s+(?:IF NOT EXISTS\s+)?([\w.]+)/i,
      );
      if (match) tag(src, match[2], match[1].toLowerCase(), num);
    }
  });
}
const summary = {
  revision,
  files: files.size,
  chunks: chunks.length,
  symbols: symbols.size,
  edges: edges.size,
};
console.log(summary);
writeFileSync(
  output,
  JSON.stringify({
    revision,
    repository,
    files: entries,
    chunks,
    symbols: [...symbols.values()],
    edges: [...edges.values()],
  }),
  { mode: 0o600, flag: "wx" },
);
