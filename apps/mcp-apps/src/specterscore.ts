import { App } from "@modelcontextprotocol/ext-apps";
import { applyHostContext, bindHostContext, esc } from "./shared";

interface ScanPayload {
  repo_path?: string;
  overall_score?: number;
  nist_grade?: string;
  dimensions?: Record<string, number>;
  findings?: Array<{
    rule_id: string;
    severity: string;
    file: string;
    line: number;
    message: string;
  }>;
}

const root = document.getElementById("root")!;
const app = new App({ name: "SpecterScore Explorer", version: "0.2.0" }, {});
let latestScan: ScanPayload | undefined;
let statusNote = "";

function render(data: ScanPayload | undefined): void {
  latestScan = data;
  if (!data) {
    root.innerHTML = `<div class="card"><strong>SpecterScore™</strong><p class="muted">No scan result received yet.</p></div>`;
    return;
  }
  const caps = app.getHostCapabilities();
  const dims = Object.entries(data.dimensions ?? {})
    .map(([k, v]) => {
      const pct = Math.max(0, Math.min(100, Number(v)));
      const color = pct >= 80 ? "var(--ok)" : pct >= 60 ? "var(--warn)" : "var(--err)";
      return `<div class="bar-wrap"><div class="row"><span class="muted">${esc(k.replace(/_/g, " "))}</span><strong>${pct.toFixed(1)}</strong></div><div class="bar-bg"><div class="bar-fill" style="width:${pct}%;background:${color}"></div></div></div>`;
    })
    .join("");

  const topFindings = (data.findings ?? []).slice(0, 15);
  const rows = topFindings
    .map(
      (f) =>
        `<tr><td>${esc(f.severity)}</td><td><code>${esc(f.rule_id)}</code></td><td>${esc(f.file)}:${f.line}</td><td>${esc(f.message)}</td></tr>`,
    )
    .join("");

  const canRescan = Boolean(caps?.serverTools && data.repo_path);
  const canAttach = Boolean(caps?.updateModelContext);
  const canMessage = Boolean(caps?.message && topFindings.length > 0);
  const actionBar =
    canRescan || canAttach || canMessage
      ? `<div class="actions">
          ${canRescan ? `<button type="button" class="btn" id="btn-rescan">Re-Scan Repo</button>` : ""}
          ${canAttach ? `<button type="button" class="btn secondary" id="btn-attach">Attach Findings Context</button>` : ""}
          ${canMessage ? `<button type="button" class="btn secondary" id="btn-fix">Ask Agent to Fix Top Findings</button>` : ""}
        </div>`
      : "";

  root.innerHTML = `
    <div class="card">
      <div class="row">
        <div>
          <div class="muted">SpecterScore™</div>
          <div class="score">${Number(data.overall_score ?? 0).toFixed(1)}<span class="muted"> / 100</span></div>
        </div>
        <div class="grade">NIST ${esc(data.nist_grade ?? "-")}</div>
      </div>
      <div class="muted">${esc(data.repo_path ?? "")}</div>
      ${actionBar}
      ${statusNote ? `<p class="muted" style="margin-top:8px">${esc(statusNote)}</p>` : ""}
    </div>
    <div class="card"><strong>8 Dimensions</strong>${dims}</div>
    ${
      rows
        ? `<div class="card"><strong>Top Findings</strong><table><thead><tr><th>Sev</th><th>Rule</th><th>Location</th><th>Issue</th></tr></thead><tbody>${rows}</tbody></table></div>`
        : `<div class="card"><p class="muted">No findings flagged.</p></div>`
    }
  `;

  document.getElementById("btn-rescan")?.addEventListener("click", () => {
    void rescanRepo();
  });
  document.getElementById("btn-attach")?.addEventListener("click", () => {
    void attachFindings();
  });
  document.getElementById("btn-fix")?.addEventListener("click", () => {
    void askAgentToFix();
  });
}

async function rescanRepo(): Promise<void> {
  if (!latestScan?.repo_path) return;
  statusNote = "Running specter_scan_repo…";
  render(latestScan);
  try {
    const res = await app.callServerTool({
      name: "specter_scan_repo",
      arguments: { path: latestScan.repo_path },
    });
    statusNote = "Scan refreshed.";
    render(res.structuredContent as ScanPayload | undefined);
  } catch (err) {
    statusNote = `Re-scan failed: ${String(err)}`;
    render(latestScan);
  }
}

async function attachFindings(): Promise<void> {
  if (!latestScan) return;
  const top = (latestScan.findings ?? [])
    .slice(0, 5)
    .map((f) => `- [${f.severity}] ${f.rule_id} (${f.file}:${f.line}): ${f.message}`)
    .join("\n");
  const summary = `SpecterScore™ ${Number(latestScan.overall_score ?? 0).toFixed(1)}/100 (NIST ${latestScan.nist_grade ?? "-"}) for ${latestScan.repo_path ?? "repo"}\n${top || "No findings."}`;
  try {
    await app.updateModelContext({ content: [{ type: "text", text: summary }] });
    statusNote = "Findings attached to your next message.";
  } catch (err) {
    statusNote = `Unable to attach context: ${String(err)}`;
  }
  render(latestScan);
}

async function askAgentToFix(): Promise<void> {
  if (!latestScan) return;
  const top = (latestScan.findings ?? [])
    .slice(0, 5)
    .map((f) => `- [${f.severity}] ${f.rule_id} (${f.file}:${f.line}): ${f.message}`)
    .join("\n");
  try {
    await app.sendMessage({
      role: "user",
      content: [
        {
          type: "text",
          text: `Fix the top SpecterScore findings in ${latestScan.repo_path ?? "this repo"}:\n${top}`,
        },
      ],
    });
    statusNote = "Fix request sent to conversation.";
  } catch (err) {
    statusNote = `Unable to send message: ${String(err)}`;
  }
  render(latestScan);
}

app.ontoolinput = ({ arguments: args }) => {
  root.innerHTML = `<div class="card"><strong>Scanning repository…</strong><p class="muted">${esc(JSON.stringify(args))}</p></div>`;
};

app.ontoolresult = (result) => {
  statusNote = "";
  render(result.structuredContent as ScanPayload | undefined);
};

app.ontoolcancelled = () => {
  statusNote = "Scan cancelled.";
  render(latestScan);
};

bindHostContext(app);

void app.connect().then(() => {
  applyHostContext(app.getHostContext());
  if (latestScan) render(latestScan);
});
