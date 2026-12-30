"use client";

import { useEffect, useState } from "react";
import { AdminGovernancePanels } from "@/components/AdminGovernancePanels";
import { enterpriseApi, type FrameworkCoverage, type TemplateItem } from "@/lib/api-enterprise";

export default function AdminPage() {
  const [templates, setTemplates] = useState<TemplateItem[]>([]);
  const [coverage, setCoverage] = useState<FrameworkCoverage[]>([]);
  const [dsText, setDsText] = useState("Contact alice@example.com or 555-123-4567");
  const [dsOut, setDsOut] = useState<string | null>(null);
  const [logs, setLogs] = useState<Array<{ seq: number; surface: string; action: string; input_sha256: string; created_at: string }>>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void Promise.all([
      enterpriseApi.listTemplates(),
      enterpriseApi.listFrameworks(),
      enterpriseApi.listVeilLogs(),
    ])
      .then(([t, f, l]) => {
        setTemplates(t.builtin);
        setCoverage(f.coverage);
        setLogs(l.logs);
      })
      .catch((e) => setError(e instanceof Error ? e.message : "Failed to load admin console"));
  }, []);

  async function testVeil() {
    try {
      const res = await enterpriseApi.inspectVeil(dsText, "reversible");
      setDsOut(JSON.stringify(res.result, null, 2));
      const l = await enterpriseApi.listVeilLogs();
      setLogs(l.logs);
    } catch (e) { setError(e instanceof Error ? e.message : "SpecterVeil inspect failed"); }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold">Admin, Templates, Compliance &amp; SpecterVeil</h1>
        <p className="text-sm text-muted">28 modernization templates, 9 industry compliance frameworks with coverage bars, and always-on SpecterVeil PII/secret inspection + append-only audit log.</p>
      </div>
      {error && <div className="rounded border border-danger/40 bg-danger/10 p-3 text-xs text-danger">{error}</div>}

      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <h2 className="font-semibold">9 Industry Compliance Frameworks (Coverage Bars)</h2>
        <div className="grid gap-3 md:grid-cols-3">
          {coverage.map((fw) => (
            <div key={fw.framework_id} className="rounded-lg border border-border bg-elevated p-3 text-xs space-y-1.5">
              <div className="flex justify-between font-semibold">
                <span>{fw.name}</span>
                <span>{fw.coverage_pct}%</span>
              </div>
              <div className="h-2 rounded bg-surface overflow-hidden">
                <div
                  className={fw.band === "green" ? "h-full bg-ok" : fw.band === "amber" ? "h-full bg-warn" : "h-full bg-danger"}
                  style={{ width: `${fw.coverage_pct}%` }}
                />
              </div>
              <div className="text-[11px] text-muted">{fw.industry}</div>
            </div>
          ))}
        </div>
      </section>

      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <h2 className="font-semibold">SpecterVeil Live Tester &amp; Append-Only Audit Log ({logs.length})</h2>
        <div className="flex flex-wrap gap-2">
          <input value={dsText} onChange={(e) => setDsText(e.target.value)} className="flex-1 min-w-64 rounded border border-border bg-elevated px-3 py-2 text-xs font-mono" />
          <button type="button" onClick={() => void testVeil()} className="rounded bg-accent px-4 py-2 text-xs font-semibold text-black">Inspect</button>
        </div>
        {dsOut && <pre className="rounded border border-border bg-elevated p-3 text-xs overflow-x-auto">{dsOut}</pre>}
      </section>

      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <h2 className="font-semibold">28 Built-in Modernization Templates</h2>
        <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
          {templates.map((t) => (
            <div key={t.id} className="rounded-lg border border-border bg-elevated p-3 text-xs">
              <div className="text-[10px] uppercase tracking-wider text-accent">{t.category}</div>
              <div className="font-semibold mt-0.5">{t.name}</div>
              <div className="text-muted mt-1">{t.source_stack} → {t.target_stack}</div>
            </div>
          ))}
        </div>
      </section>

      <AdminGovernancePanels />
    </div>
  );
}
