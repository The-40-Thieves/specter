"use client";

import { useEffect, useState } from "react";
import { extendedApi } from "@/lib/api-extended";

export function VmcpAndRecipesPanel({ projectId, repoPath }: { projectId: string; repoPath: string }) {
  const [recipes, setRecipes] = useState<Array<{ id: string; name: string; language: string; tool: string; tool_installed: boolean }>>([]);
  const [recipeOut, setRecipeOut] = useState<string | null>(null);
  const [vmcpText, setVmcpText] = useState("Notify alice@example.com about release v1.0");
  const [vmcpOut, setVmcpOut] = useState<{ veil_action: string; leaf_sha256: string; inclusion_root: string; result: unknown } | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    void extendedApi.listRecipes().then((r) => setRecipes(r.recipes)).catch(() => {});
  }, []);

  async function previewRecipe(id: string) {
    if (!projectId) { setErr("Create a project first."); return; }
    setBusy(true); setErr(null);
    try {
      const res = await extendedApi.runRecipe(projectId, { recipe_id: id, repo_path: repoPath, dry_run: true });
      setRecipeOut(JSON.stringify(res.result, null, 2));
    } catch (e) {
      setErr(e instanceof Error ? e.message : "Recipe preview failed");
    } finally { setBusy(false); }
  }

  async function invokeVmcp() {
    setBusy(true); setErr(null);
    try {
      const res = await extendedApi.vmcpCall({ server_slug: "specter-self", tool_name: "veil_scan", arguments: { text: vmcpText }, mode: "read" });
      setVmcpOut({
        veil_action: res.veil_action,
        leaf_sha256: res.transparency_bundle.leaf_sha256,
        inclusion_root: res.transparency_bundle.inclusion_root,
        result: res.result,
      });
    } catch (e) {
      setErr(e instanceof Error ? e.message : "vMCP call failed");
    } finally { setBusy(false); }
  }

  return (
    <div className="space-y-6">
      {err && <div className="rounded-lg border border-danger/40 bg-danger/10 p-3 text-xs text-danger">{err}</div>}

      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <h2 className="font-semibold">Virtual MCP Gateway (vMCP) &amp; agent-decision/v0.1 Attestation</h2>
        <p className="text-xs text-muted">Invokes tenant-scoped MCP tools through SpecterVeil PII shielding and returns an Ed25519 DSSE attestation + RFC 6962 TransparencyBundle.</p>
        <div className="flex flex-wrap gap-2">
          <input value={vmcpText} onChange={(e) => setVmcpText(e.target.value)} className="flex-1 min-w-64 rounded border border-border bg-elevated px-3 py-2 text-sm" />
          <button type="button" onClick={() => void invokeVmcp()} disabled={busy} className="rounded bg-accent px-4 py-2 text-sm font-semibold text-black disabled:opacity-50">
            Invoke vMCP (veil_scan)
          </button>
        </div>
        {vmcpOut && (
          <div className="rounded border border-border bg-elevated p-3 text-xs space-y-1 font-mono">
            <div><span className="text-muted">veil_action:</span> <span className="text-ok">{vmcpOut.veil_action}</span></div>
            <div className="break-all"><span className="text-muted">leaf_sha256:</span> {vmcpOut.leaf_sha256}</div>
            <div className="break-all"><span className="text-muted">inclusion_root:</span> {vmcpOut.inclusion_root}</div>
          </div>
        )}
      </section>

      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <h2 className="font-semibold">Deterministic AST Refactoring Recipes ({recipes.length})</h2>
        <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
          {recipes.map((r) => (
            <button key={r.id} type="button" onClick={() => void previewRecipe(r.id)} disabled={busy} className="text-left rounded border border-border bg-elevated p-3 text-xs hover:border-accent">
              <div className="font-semibold">{r.name}</div>
              <div className="text-muted">{r.language} · {r.tool}</div>
              <div className={r.tool_installed ? "text-ok mt-1" : "text-warn mt-1"}>{r.tool_installed ? "READY" : "missing"}</div>
            </button>
          ))}
        </div>
        {recipeOut && <pre className="rounded border border-border bg-elevated p-3 text-xs overflow-x-auto">{recipeOut}</pre>}
      </section>
    </div>
  );
}
