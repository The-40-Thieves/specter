import { App } from "@modelcontextprotocol/ext-apps";
import { applyHostContext, bindHostContext, esc } from "./shared";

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
const app = new App({ name: "Specter Pipeline Gate", version: "0.2.0" }, {});
let latestGate: GatePayload | undefined;
let statusNote = "";

function render(data: GatePayload | undefined): void {
  latestGate = data;
  if (!data) {
    root.innerHTML = `<div class="card"><h1>Specter Pipeline Gate</h1><p class="muted">No gate payload received yet.</p></div>`;
    return;
  }
  const caps = app.getHostCapabilities();
  const passed = data.policy?.passed ?? data.decision === "approved";
  const badgeClass = passed ? "pass" : "fail";
  const badgeText = data.decision ? data.decision.toUpperCase() : passed ? "POLICY PASS" : "POLICY DENY";
  const violationList = data.policy?.violations ?? [];
  const violations = violationList.map((v) => `<li>${esc(v)}</li>`).join("");
  const warnings = (data.policy?.warnings ?? []).map((w) => `<li>${esc(w)}</li>`).join("");
  const options = (data.options ?? [])
    .map(
      (opt) =>
        `<div class="card"><strong>${esc(opt.name)}</strong> <span class="muted">(${esc(opt.id)})</span><p class="muted">${esc(opt.rationale ?? "")}</p></div>`,
    )
    .join("");

  const canAttach = Boolean(caps?.updateModelContext);
  const canMessage = Boolean(caps?.message && violationList.length > 0);
  const actionBar =
    canAttach || canMessage
      ? `<div class="actions">
          ${canAttach ? `<button type="button" class="btn secondary" id="btn-attach">Attach Gate Summary</button>` : ""}
          ${canMessage ? `<button type="button" class="btn" id="btn-remediate">Request Remediation</button>` : ""}
        </div>`
      : "";

  root.innerHTML = `
    <div class="card">
      <div class="row">
        <h1>${esc(data.title ?? "Stage Gate")}</h1>
        <span class="badge ${badgeClass}">${esc(badgeText)}</span>
      </div>
      <p class="muted">Stage: <strong>${esc(data.stage ?? "unknown")}</strong> · Digest: <code>${esc((data.content_sha256 ?? "").slice(0, 16))}</code></p>
      ${data.signature_hex ? `<p class="muted">Ed25519 Key: <code>${esc(data.ed25519_key_id)}</code> · Sig: <code>${esc(data.signature_hex.slice(0, 24))}…</code></p>` : ""}
      ${actionBar}
      ${statusNote ? `<p class="muted" style="margin-top:8px">${esc(statusNote)}</p>` : ""}
    </div>
    ${options ? `<div class="card"><strong>Architecture Options</strong>${options}</div>` : ""}
    ${violations ? `<div class="card"><strong style="color:var(--err)">Policy Violations</strong><ul>${violations}</ul></div>` : ""}
    ${warnings ? `<div class="card"><strong style="color:var(--muted)">Policy Warnings</strong><ul>${warnings}</ul></div>` : ""}
  `;

  document.getElementById("btn-attach")?.addEventListener("click", () => {
    void attachSummary();
  });
  document.getElementById("btn-remediate")?.addEventListener("click", () => {
    void requestRemediation();
  });
}

async function attachSummary(): Promise<void> {
  if (!latestGate) return;
  const summary = `Specter Gate "${latestGate.title ?? "Stage Gate"}" (${latestGate.stage ?? "unknown"}): ${latestGate.decision ?? (latestGate.policy?.passed ? "PASS" : "DENY")}; violations=${(latestGate.policy?.violations ?? []).length}; digest=${(latestGate.content_sha256 ?? "").slice(0, 16)}`;
  try {
    await app.updateModelContext({
      content: [{ type: "text", text: summary }],
    });
    statusNote = "Gate summary attached to your next message.";
  } catch (err) {
    statusNote = `Unable to attach context: ${String(err)}`;
  }
  render(latestGate);
}

async function requestRemediation(): Promise<void> {
  if (!latestGate) return;
  const list = (latestGate.policy?.violations ?? []).map((v) => `- ${v}`).join("\n");
  try {
    await app.sendMessage({
      role: "user",
      content: [
        {
          type: "text",
          text: `Remediate the Regorus policy violations for Specter gate "${latestGate.title ?? "Stage Gate"}" (${latestGate.stage ?? "unknown"}):\n${list}`,
        },
      ],
    });
    statusNote = "Remediation request sent to conversation.";
  } catch (err) {
    statusNote = `Unable to send message: ${String(err)}`;
  }
  render(latestGate);
}

app.ontoolinput = ({ arguments: args }) => {
  root.innerHTML = `<div class="card"><h1>Evaluating Gate…</h1><pre>${esc(JSON.stringify(args, null, 2))}</pre></div>`;
};

app.ontoolresult = (result) => {
  statusNote = "";
  render(result.structuredContent as GatePayload | undefined);
};

app.ontoolcancelled = () => {
  statusNote = "Gate evaluation cancelled.";
  render(latestGate);
};

bindHostContext(app);

void app.connect().then(() => {
  applyHostContext(app.getHostContext());
  if (latestGate) render(latestGate);
});
