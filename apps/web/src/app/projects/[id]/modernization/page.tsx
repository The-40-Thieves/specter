"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { useParams } from "next/navigation";
import { api, type RepoScan } from "@/lib/api";
import { extendedApi } from "@/lib/api-extended";

export default function ModernizationPage() {
  const { id: projectId } = useParams<{ id: string }>();
  const [scanPath, setScanPath] = useState("E:\\Projects\\specter");
  const [scans, setScans] = useState<RepoScan[]>([]);
  const [deltaMsg, setDeltaMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function load() {
    try {
      const res = await api.listScans(projectId);
      setScans(res.scans);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load scans");
    }
  }

  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [projectId]);

  async function onScan(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await api.runScan(projectId, scanPath.trim());
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Scan failed");
    } finally {
      setBusy(false);
    }
  }

  async function onCompare() {
    const res = await extendedApi.compareScans(projectId);
    setDeltaMsg(
      res.comparable
        ? `Previous ${res.previous_score?.toFixed(1)} (${res.previous_grade}) → Current ${res.current_score?.toFixed(1)} (${res.current_grade}) · Δ ${(res.delta ?? 0) >= 0 ? "+" : ""}${res.delta}`
        : res.message ?? "Need at least 2 scans to compare.",
    );
  }

  const latest = scans[0];
  const m = (latest?.metrics_json ?? {}) as Record<string, unknown>;
  const nistCsf = (m.nist_csf ?? {}) as Record<string, number>;
  const pqc = Array.isArray(m.pqc_findings) ? (m.pqc_findings as Array<{ algorithm: string; file: string; line: number; recommended_replacement: string }>) : [];
  const maturity = typeof m.maturity_tier === "string" ? m.maturity_tier : "—";

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p className="text-xs text-muted">
            <Link href={`/projects/${projectId}`} className="hover:text-ink">
              Pipeline Studio
            </Link>{" "}
            / Modernization
          </p>
          <h1 className="text-2xl font-semibold mt-1">SpecterScore™ Explorer</h1>
        </div>
      </div>

      <form onSubmit={(e) => void onScan(e)} className="rounded-xl border border-border bg-surface p-4 flex flex-col sm:flex-row gap-3">
        <input
          value={scanPath}
          onChange={(e) => setScanPath(e.target.value)}
          placeholder="Local repo path to scan with tree-sitter…"
          className="flex-1 rounded-md border border-border bg-canvas px-3 py-2 text-sm text-ink"
        />
        <button
          type="submit"
          disabled={busy}
          className="rounded-md bg-accent text-canvas px-4 py-2 text-sm font-semibold disabled:opacity-50"
        >
          {busy ? "Scanning…" : "Run tree-sitter Scan"}
        </button>
      </form>

      {error && (
        <div role="alert" className="rounded-lg border border-danger/50 bg-danger/10 p-3 text-sm">
          {error}
        </div>
      )}

      {latest ? (
        <div className="space-y-6">
          <div className="rounded-xl border border-border bg-surface p-6 flex flex-wrap items-center justify-between gap-4">
            <div>
              <div className="text-xs text-muted">Overall Health Score · Maturity: <strong>{maturity}</strong></div>
              <div className="text-4xl font-bold mt-1">
                {latest.overall_score.toFixed(1)}
                <span className="text-lg text-muted font-normal"> / 100</span>
              </div>
              <div className="text-xs text-muted mt-1">{latest.repo_ref}</div>
              {deltaMsg && <div className="text-xs text-accent mt-2">{deltaMsg}</div>}
            </div>
            <div className="flex flex-wrap items-center gap-3">
              <button type="button" onClick={() => void onCompare()} className="rounded border border-accent/40 bg-accent/15 px-3 py-2 text-xs text-accent">Compare Scans</button>
              <a href={extendedApi.scanReportHtmlUrl(projectId, scanPath)} target="_blank" rel="noreferrer" className="rounded border border-border bg-elevated px-3 py-2 text-xs hover:text-accent">HTML/PDF Report</a>
              <div className="rounded-xl border border-border bg-elevated px-6 py-4 text-center">
                <div className="text-xs text-muted">NIST CSF Grade</div>
                <div className="text-3xl font-bold text-accent">{latest.nist_grade}</div>
              </div>
            </div>
          </div>
          {Object.keys(nistCsf).length > 0 && (
            <div className="rounded-xl border border-border bg-surface p-4 grid gap-2 sm:grid-cols-6 text-center text-xs">
              {Object.entries(nistCsf).map(([k, v]) => (
                <div key={k} className="rounded bg-elevated p-2"><div className="uppercase text-[10px] text-muted">{k}</div><div className="font-bold text-sm">{Number(v).toFixed(1)}</div></div>
              ))}
            </div>
          )}
          {pqc.length > 0 && (
            <div className="rounded-xl border border-warn/40 bg-warn/10 p-4 text-xs space-y-1">
              <div className="font-semibold text-warn">NIST IR 8547 Post-Quantum Crypto Findings ({pqc.length})</div>
              {pqc.slice(0, 6).map((f, i) => <div key={i}>{f.algorithm} in {f.file}:{f.line} → migrate to {f.recommended_replacement}</div>)}
            </div>
          )}

          <div className="rounded-xl border border-border bg-surface p-5">
            <h2 className="text-sm font-semibold mb-4">8 Engineering Dimensions</h2>
            <div className="grid gap-4 sm:grid-cols-2">
              {Object.entries(latest.dimensions_json).map(([dim, score]) => {
                const pct = Math.max(0, Math.min(100, Number(score)));
                const barColor =
                  pct >= 80 ? "bg-ok" : pct >= 60 ? "bg-warn" : "bg-danger";
                return (
                  <div key={dim} className="space-y-1">
                    <div className="flex justify-between text-xs">
                      <span className="capitalize text-muted">{dim.replace(/_/g, " ")}</span>
                      <span className="font-semibold">{pct.toFixed(1)}</span>
                    </div>
                    <div className="h-2 rounded-full bg-canvas border border-border overflow-hidden">
                      <div className={`h-full ${barColor}`} style={{ width: `${pct}%` }} />
                    </div>
                  </div>
                );
              })}
            </div>
          </div>

          <div className="rounded-xl border border-border bg-surface p-5 overflow-x-auto">
            <h2 className="text-sm font-semibold mb-3">
              Findings ({latest.findings_json.length})
            </h2>
            {latest.findings_json.length === 0 ? (
              <p className="text-sm text-muted">Zero issues flagged across scanned files.</p>
            ) : (
              <table className="w-full text-xs">
                <thead>
                  <tr className="border-b border-border text-muted text-left">
                    <th className="py-2 pr-3">Severity</th>
                    <th className="py-2 pr-3">Rule</th>
                    <th className="py-2 pr-3">Location</th>
                    <th className="py-2 pr-3">Message</th>
                    <th className="py-2">Remediation</th>
                  </tr>
                </thead>
                <tbody>
                  {latest.findings_json.slice(0, 50).map((f, i) => (
                    <tr key={i} className="border-b border-border/50">
                      <td className="py-2 pr-3 uppercase font-medium">{f.severity}</td>
                      <td className="py-2 pr-3"><code>{f.rule_id}</code></td>
                      <td className="py-2 pr-3 text-muted">{f.file}:{f.line}</td>
                      <td className="py-2 pr-3">{f.message}</td>
                      <td className="py-2 text-muted">{f.remediation}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </div>
      ) : (
        <div className="rounded-xl border border-dashed border-border bg-surface p-8 text-center text-sm text-muted">
          No scans recorded yet. Run a deterministic <code>tree-sitter</code> scan above.
        </div>
      )}
    </div>
  );
}
