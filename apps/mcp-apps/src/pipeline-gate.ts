import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
} from "@modelcontextprotocol/ext-apps";

interface GatePayload {
  stage?: string;
  title?: string;
  status?: string;
  artifact_id?: string;
  content_sha256?: string;
  decision?: string;
  policy?: {
    passed?: boolean;
    violations?: string[];
    warnings?: string[];
  };
  options?: Array<{
    id: string;
    name: string;
    rationale?: string;
  }>;
  signature_hex?: string;
  ed25519_key_id?: string;
}

const root = document.getElementById("root")!;
const app = new App({ name: "Specter Pipeline Gate", version: "0.1.0" }, {});

function esc(raw: unknown): string {
  return String(raw ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function render(data: GatePayload | undefined): void {
  if (!data) {
    root.innerHTML = `<div class="card"><h1>Specter Pipeline Gate</h1><p class="muted">No gate payload received yet.</p></div>`;
    return;
  }
  const passed = data.policy?.passed ?? data.decision === "approved";
  const badgeClass = passed ? "pass" : "fail";
  const badgeText = data.decision ? data.decision.toUpperCase() : passed ? "POLICY PASS" : "POLICY DENY";
  const violations = (data.policy?.violations ?? [])
    .map((v) => `<li>${esc(v)}</li>`)
    .join("");
  const warnings = (data.policy?.warnings ?? [])
    .map((w) => `<li>${esc(w)}</li>`)
    .join("");
  const options = (data.options ?? [])
    .map(
      (opt) =>
        `<div class="card"><strong>${esc(opt.name)}</strong> <span class="muted">(${esc(opt.id)})</span><p class="muted">${esc(opt.rationale ?? "")}</p></div>`,
    )
    .join("");

  root.innerHTML = `
    <div class="card">
      <div class="row">
        <h1>${esc(data.title ?? "Stage Gate")}</h1>
        <span class="badge ${badgeClass}">${esc(badgeText)}</span>
      </div>
      <p class="muted">Stage: <strong>${esc(data.stage ?? "unknown")}</strong> · Digest: <code>${esc((data.content_sha256 ?? "").slice(0, 16))}</code></p>
      ${data.signature_hex ? `<p class="muted">Ed25519 Key: <code>${esc(data.ed25519_key_id)}</code> · Sig: <code>${esc(data.signature_hex.slice(0, 24))}…</code></p>` : ""}
    </div>
    ${options ? `<div class="card"><strong>Architecture Options</strong>${options}</div>` : ""}
    ${violations ? `<div class="card"><strong style="color:var(--err)">Policy Violations</strong><ul>${violations}</ul></div>` : ""}
    ${warnings ? `<div class="card"><strong style="color:var(--muted)">Policy Warnings</strong><ul>${warnings}</ul></div>` : ""}
  `;
}

app.ontoolinput = ({ arguments: args }) => {
  root.innerHTML = `<div class="card"><h1>Evaluating Gate…</h1><pre>${esc(JSON.stringify(args, null, 2))}</pre></div>`;
};

app.ontoolresult = (result) => {
  const sc = result.structuredContent as GatePayload | undefined;
  render(sc);
};

app.onhostcontextchanged = (ctx) => {
  if (ctx.theme) applyDocumentTheme(ctx.theme);
  if (ctx.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
};

void app.connect().then(() => {
  const ctx = app.getHostContext();
  if (ctx?.theme) applyDocumentTheme(ctx.theme);
  if (ctx?.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
});
