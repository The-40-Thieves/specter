"use client";

import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import { enterpriseApi, type KnowledgeGraphReport } from "@/lib/api-enterprise";
import { extendedApi } from "@/lib/api-extended";

type SymbolSummary = {
  symbol_count: number;
  edge_count: number;
  scip_imported: boolean;
  scip_symbols: number;
  top_symbols: Array<{ id: string; name: string; kind: string; file: string; line: number; callers: number; callees: number; blast_radius: number }>;
  dead_symbols: Array<{ id: string; name: string; kind: string; file: string; line: number }>;
};

export default function KnowledgeGraphPage() {
  const [projectId, setProjectId] = useState("");
  const [repoPath, setRepoPath] = useState("E:/Projects/specter");
  const [graph, setGraph] = useState<KnowledgeGraphReport | null>(null);
  const [symbols, setSymbols] = useState<SymbolSummary | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void api.listProjects().then((res) => {
      if (res.projects[0]) setProjectId(res.projects[0].id);
    }).catch(() => {});
  }, []);

  async function analyze() {
    if (!projectId) {
      setError("Create a project on Home first to attach Knowledge Graph queries.");
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const [res, symRes] = await Promise.all([
        enterpriseApi.knowledgeGraph(projectId, repoPath),
        extendedApi.symbolGraph(projectId, repoPath),
      ]);
      setGraph(res.graph);
      setSymbols(symRes.symbol_graph);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to analyze graph");
    } finally {
      setLoading(false);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold">Code Knowledge Graph</h1>
        <p className="text-sm text-muted">PageRank hotspots, blast radius, 6 Architecture Rules, code clones, and git co-change detection.</p>
      </div>
      <div className="flex flex-wrap gap-2">
        <input value={repoPath} onChange={(e) => setRepoPath(e.target.value)} className="flex-1 min-w-64 rounded border border-border bg-elevated px-3 py-2 text-sm" placeholder="Repository path" />
        <button type="button" onClick={() => void analyze()} disabled={loading} className="rounded bg-accent px-4 py-2 text-sm font-semibold text-black disabled:opacity-50">
          {loading ? "Analyzing..." : "Analyze Graph"}
        </button>
      </div>
      {error && <div className="rounded-lg border border-danger/40 bg-danger/10 p-3 text-xs text-danger">{error}</div>}
      {graph && (
        <div className="space-y-6">
          <div className="grid gap-3 sm:grid-cols-4">
            <Stat label="Nodes" value={graph.node_count} />
            <Stat label="Edges" value={graph.edge_count} />
            <Stat label="Clones" value={graph.clones.length} />
            <Stat label="Co-Change Pairs" value={graph.co_changes.length} />
          </div>
          <section className="rounded-xl border border-border bg-surface p-5">
            <h2 className="font-semibold mb-3">6 Architecture Rules</h2>
            <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
              {graph.architecture_rules.map((r) => (
                <div key={r.rule_id} className="rounded-lg border border-border bg-elevated p-3">
                  <div className="flex justify-between text-xs">
                    <span className="font-mono text-muted">{r.rule_id}</span>
                    <span className={r.status === "pass" ? "text-ok font-semibold" : r.status === "fail" ? "text-danger font-semibold" : "text-warn font-semibold"}>
                      {r.status.toUpperCase()}
                    </span>
                  </div>
                  <div className="mt-1 text-sm font-medium">{r.name}</div>
                  <div className="text-xs text-muted">{r.count} hits</div>
                </div>
              ))}
            </div>
          </section>
          <section className="rounded-xl border border-border bg-surface p-5 overflow-x-auto">
            <h2 className="font-semibold mb-3">Top PageRank &amp; Blast Radius Files</h2>
            <table className="w-full text-left text-xs">
              <thead className="text-muted border-b border-border">
                <tr><th className="py-2 pr-4">File</th><th className="pr-4">PageRank</th><th className="pr-4">Blast Radius</th><th className="pr-4">Degree</th><th>LOC</th></tr>
              </thead>
              <tbody>
                {graph.top_nodes.slice(0, 20).map((n) => (
                  <tr key={n.id} className="border-b border-border/50">
                    <td className="py-2 pr-4 font-mono">{n.id}</td>
                    <td className="pr-4">{n.pagerank.toFixed(4)}</td>
                    <td className="pr-4">{n.blast_radius}</td>
                    <td className="pr-4">{n.degree}</td>
                    <td>{n.loc}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
          {symbols && (
            <section className="rounded-xl border border-border bg-surface p-5 space-y-4 overflow-x-auto">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 className="font-semibold">Tree-sitter Symbol Call Graph</h2>
                <div className="text-xs text-muted">
                  {symbols.symbol_count} symbols · {symbols.edge_count} call edges · SCIP: {symbols.scip_imported ? `imported (${symbols.scip_symbols})` : "none"} · {symbols.dead_symbols.length} dead candidates
                </div>
              </div>
              <table className="w-full text-left text-xs">
                <thead className="text-muted border-b border-border">
                  <tr><th className="py-2 pr-4">Symbol</th><th className="pr-4">Kind</th><th className="pr-4">File</th><th className="pr-4">Callers</th><th className="pr-4">Callees</th><th>Blast Radius</th></tr>
                </thead>
                <tbody>
                  {symbols.top_symbols.slice(0, 15).map((s) => (
                    <tr key={s.id} className="border-b border-border/50">
                      <td className="py-2 pr-4 font-mono">{s.name}</td>
                      <td className="pr-4 text-muted">{s.kind}</td>
                      <td className="pr-4 font-mono">{s.file}:{s.line}</td>
                      <td className="pr-4">{s.callers}</td>
                      <td className="pr-4">{s.callees}</td>
                      <td className="font-semibold">{s.blast_radius}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </section>
          )}
        </div>
      )}
    </div>
  );
}

function Stat({ label, value }: { label: string; value: number }) {
  return (
    <div className="rounded-xl border border-border bg-surface p-4">
      <div className="text-xs text-muted">{label}</div>
      <div className="text-2xl font-bold">{value}</div>
    </div>
  );
}
