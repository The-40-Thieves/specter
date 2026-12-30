"use client";

import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { enterpriseApi } from "@/lib/api-enterprise";
import { VmcpAndRecipesPanel } from "@/components/VmcpAndRecipesPanel";

export default function WorkbenchPage() {
  const [projectId, setProjectId] = useState("");
  const [repoPath, setRepoPath] = useState("E:/Projects/specter");
  const [scanResult, setScanResult] = useState<{ tools: Array<{ tool: string; status: string; findings_count: number; duration_ms: number; note: string }>; findings: Array<{ tool: string; rule_id: string; severity: string; file: string; line: number; message: string }> } | null>(null);
  const [runner, setRunner] = useState("claude");
  const [story, setStory] = useState("WO-001");
  const [prompt, setPrompt] = useState("Audit auth middleware and add regression tests.");
  const [agentOut, setAgentOut] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void api.listProjects().then((r) => {
      if (r.projects[0]) setProjectId(r.projects[0].id);
    }).catch(() => {});
  }, []);

  async function runScanners() {
    if (!projectId) { setError("Create a project first."); return; }
    setBusy(true); setError(null);
    try {
      const res = await enterpriseApi.runCodeScan(projectId, repoPath, ["gitleaks", "cargo-audit", "trivy", "bandit"]);
      setScanResult(res.scan);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Code scan failed");
    } finally { setBusy(false); }
  }

  async function dispatchAgent() {
    if (!projectId) { setError("Create a project first."); return; }
    setBusy(true); setError(null);
    try {
      const res = await enterpriseApi.runCodingAgent(projectId, { runner, story_code: story, prompt, repo_path: repoPath, dry_run: true });
      setAgentOut(JSON.stringify(res.run, null, 2));
    } catch (e) {
      setError(e instanceof Error ? e.message : "Agent preview failed");
    } finally { setBusy(false); }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold">Review Workbench &amp; Coding Agents</h1>
        <p className="text-sm text-muted">Run installed local security CLIs (<code>gitleaks</code>, <code>trivy</code>, <code>cargo-audit</code>, <code>bandit</code>) and preview Work Orders for Claude Code, Codex, Grok Build, Hermes Agent, Gemini CLI, or OpenCode ACP.</p>
      </div>
      {error && <div className="rounded-lg border border-danger/40 bg-danger/10 p-3 text-xs text-danger">{error}</div>}

      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <h2 className="font-semibold">Local Security Scanner Bridge</h2>
        <div className="flex flex-wrap gap-2">
          <input value={repoPath} onChange={(e) => setRepoPath(e.target.value)} className="flex-1 min-w-64 rounded border border-border bg-elevated px-3 py-2 text-sm" />
          <button type="button" onClick={() => void runScanners()} disabled={busy} className="rounded bg-accent px-4 py-2 text-sm font-semibold text-black disabled:opacity-50">
            Run Local Scanners
          </button>
        </div>
        {scanResult && (
          <div className="space-y-3">
            <div className="grid gap-2 sm:grid-cols-4">
              {scanResult.tools.map((t) => (
                <div key={t.tool} className="rounded border border-border bg-elevated p-3 text-xs">
                  <div className="font-semibold">{t.tool}</div>
                  <div className={t.status === "ok" ? "text-ok" : "text-warn"}>{t.status} · {t.findings_count} findings</div>
                  <div className="text-muted">{t.duration_ms} ms</div>
                </div>
              ))}
            </div>
            {scanResult.findings.length > 0 && (
              <ul className="space-y-1 text-xs">
                {scanResult.findings.slice(0, 15).map((f, i) => (
                  <li key={`${f.rule_id}-${i}`} className="rounded border border-border bg-elevated px-3 py-2">
                    <span className="font-semibold text-warn">[{f.tool}/{f.severity}]</span> {f.rule_id} — {f.file}:{f.line} — {f.message}
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </section>

      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <h2 className="font-semibold">Work Order Coding Agent Dispatcher (Dry-Run Preview)</h2>
        <div className="grid gap-3 sm:grid-cols-3">
          <select value={runner} onChange={(e) => setRunner(e.target.value)} className="rounded border border-border bg-elevated px-3 py-2 text-sm">
            <option value="claude">Claude Code CLI</option>
            <option value="codex">OpenAI Codex CLI</option>
            <option value="grok">Grok Build CLI</option>
            <option value="hermes">Hermes Agent CLI</option>
            <option value="gemini">Gemini CLI</option>
            <option value="gemini-acp">Gemini ACP (JSON-RPC)</option>
            <option value="acp">OpenCode ACP (JSON-RPC)</option>
            <option value="mock">Mock Simulator</option>
          </select>
          <input value={story} onChange={(e) => setStory(e.target.value)} placeholder="WO-001" className="rounded border border-border bg-elevated px-3 py-2 text-sm" />
          <button type="button" onClick={() => void dispatchAgent()} disabled={busy} className="rounded bg-accent px-4 py-2 text-sm font-semibold text-black disabled:opacity-50">
            Preview Governed Run
          </button>
        </div>
        <textarea value={prompt} onChange={(e) => setPrompt(e.target.value)} rows={3} className="w-full rounded border border-border bg-elevated px-3 py-2 text-sm" />
        {agentOut && <pre className="overflow-x-auto rounded border border-border bg-elevated p-3 text-xs">{agentOut}</pre>}
      </section>

      <VmcpAndRecipesPanel projectId={projectId} repoPath={repoPath} />
    </div>
  );
}
