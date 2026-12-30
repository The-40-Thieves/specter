"use client";

import { useEffect, useState } from "react";
import { enterpriseApi, type LocalToolchainReport } from "@/lib/api-enterprise";

export default function InsightsPage() {
  const [insights, setInsights] = useState<Record<string, number>>({});
  const [tools, setTools] = useState<LocalToolchainReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void Promise.all([enterpriseApi.getInsights(), enterpriseApi.localTools()])
      .then(([i, t]) => { setInsights(i.insights); setTools(t.toolchain); })
      .catch((e) => setError(e instanceof Error ? e.message : "Failed to load insights"));
  }, []);

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold">Insights, Economics &amp; Local Toolchain</h1>
        <p className="text-sm text-muted">Delivery velocity, estimated saved hours, SpecterVeil masking volume, and read-only inventory of CLIs detected on this machine.</p>
      </div>
      {error && <div className="rounded border border-danger/40 bg-danger/10 p-3 text-xs text-danger">{error}</div>}
      <div className="grid gap-3 sm:grid-cols-3 lg:grid-cols-5">
        {Object.entries(insights).map(([k, v]) => (
          <div key={k} className="rounded-xl border border-border bg-surface p-4">
            <div className="text-[11px] text-muted">{k.replace(/_/g, " ")}</div>
            <div className="text-xl font-bold mt-1">{Number.isInteger(v) ? v : v.toFixed(1)}</div>
          </div>
        ))}
      </div>
      {tools && (
        <section className="rounded-xl border border-border bg-surface p-5 space-y-4">
          <h2 className="font-semibold">Local Machine CLIs ({tools.total_found} detected)</h2>
          <div className="grid gap-4 md:grid-cols-2">
            {Object.entries(tools.tools_by_category).map(([cat, list]) => (
              <div key={cat} className="rounded-lg border border-border bg-elevated p-4">
                <h3 className="text-xs font-semibold uppercase tracking-wider text-accent mb-2">{cat.replace(/_/g, " ")} ({list.length})</h3>
                <ul className="space-y-1 text-xs">
                  {list.map((t) => (
                    <li key={t.name} className="flex justify-between gap-2">
                      <span className="font-mono font-medium">{t.name}</span>
                      <span className="text-muted truncate">{t.integration_role}</span>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
