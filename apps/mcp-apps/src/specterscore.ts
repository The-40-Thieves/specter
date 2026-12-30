import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
} from "@modelcontextprotocol/ext-apps";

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
const app = new App({ name: "SpecterScore Explorer", version: "0.1.0" }, {});

function esc(raw: unknown): string {
  return String(raw ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function render(data: ScanPayload | undefined): void {
  if (!data) {
    root.innerHTML = `<div class="card"><strong>SpecterScore™</strong><p class="muted">No scan result received yet.</p></div>`;
    return;
  }
  const dims = Object.entries(data.dimensions ?? {})
    .map(([k, v]) => {
      const pct = Math.max(0, Math.min(100, Number(v)));
      const color = pct >= 80 ? "var(--ok)" : pct >= 60 ? "var(--warn)" : "var(--err)";
      return `<div class="bar-wrap"><div class="row"><span class="muted">${esc(k.replace(/_/g, " "))}</span><strong>${pct.toFixed(1)}</strong></div><div class="bar-bg"><div class="bar-fill" style="width:${pct}%;background:${color}"></div></div></div>`;
    })
    .join("");

  const rows = (data.findings ?? [])
    .slice(0, 15)
    .map(
      (f) =>
        `<tr><td>${esc(f.severity)}</td><td><code>${esc(f.rule_id)}</code></td><td>${esc(f.file)}:${f.line}</td><td>${esc(f.message)}</td></tr>`,
    )
    .join("");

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
    </div>
    <div class="card"><strong>8 Dimensions</strong>${dims}</div>
    ${
      rows
        ? `<div class="card"><strong>Top Findings</strong><table><thead><tr><th>Sev</th><th>Rule</th><th>Location</th><th>Issue</th></tr></thead><tbody>${rows}</tbody></table></div>`
        : `<div class="card"><p class="muted">No findings flagged.</p></div>`
    }
  `;
}

app.ontoolresult = (result) => render(result.structuredContent as ScanPayload | undefined);
app.onhostcontextchanged = (ctx) => {
  if (ctx.theme) applyDocumentTheme(ctx.theme);
  if (ctx.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
};

void app.connect().then(() => {
  const ctx = app.getHostContext();
  if (ctx?.theme) applyDocumentTheme(ctx.theme);
  if (ctx?.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
});
