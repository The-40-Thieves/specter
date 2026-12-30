"use client";

import { useEffect, useState } from "react";
import { getInsights, localTools } from "@/lib/api-enterprise";
import { metricsJson, type HttpMetrics } from "@/lib/api-extended";

/** Fetch each resource independently so a failed inventory cannot hide API health. */
function useSnapshot<T>(load: () => Promise<T>) {
  const [revision, setRevision] = useState(0);
  const [data, setData] = useState<T>();
  const [error, setError] = useState<string>();
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(undefined);
    void load()
      .then((value) => {
        if (active) setData(value);
      })
      .catch((e) => {
        if (!active) return;
        setData(undefined);
        setError(e instanceof Error ? e.message : "Request failed");
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => { active = false; };
  }, [load, revision]);

  return { data, error, loading, refresh: () => setRevision((n) => n + 1) };
}

function HttpSummary({ metrics }: { metrics: HttpMetrics }) {
  const readings = [
    ["Completed", metrics.requests_total],
    ["Mean latency", `${metrics.avg_latency_ms} ms`],
    ["In flight", metrics.in_flight],
    ["Cancelled", metrics.cancelled_total],
    ["Errors (4xx + 5xx)", metrics.errors_total],
    ["Server errors (5xx)", metrics.server_errors_total],
    ["Timeouts (504)", metrics.gateway_timeouts_total],
  ] as const;
  return (
    <dl className="grid grid-cols-2 gap-4 sm:grid-cols-4 lg:grid-cols-7">
      {readings.map(([label, value]) => (
        <div key={label}>
          <dt className="text-xs text-muted">{label}</dt>
          <dd className="mt-1 text-lg font-semibold tabular-nums">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

export default function InsightsPage() {
  const analytics = useSnapshot(getInsights);
  const inventory = useSnapshot(localTools);
  const http = useSnapshot(metricsJson);
  const tools = inventory.data?.toolchain;

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold">Insights, Economics &amp; Local Toolchain</h1>
        <p className="text-sm text-muted">Delivery velocity, estimated saved hours, SpecterVeil masking volume, and read-only inventory of CLIs detected on this machine.</p>
      </div>
      <section aria-labelledby="http-title" className="space-y-4 rounded-xl border border-border bg-surface p-5">
        <div className="flex items-center justify-between gap-3">
          <h2 id="http-title" className="font-semibold">HTTP activity</h2>
          <button className="rounded border border-border px-3 py-1 text-sm disabled:opacity-60"
            disabled={http.loading} onClick={http.refresh}>
            {http.loading ? "Loading…" : "Refresh metrics"}
          </button>
        </div>
        {http.error && <p role="alert" className="text-sm text-danger">HTTP metrics unavailable — {http.error}</p>}
        <div aria-live="polite" aria-busy={http.loading}>
          {http.data && <HttpSummary metrics={http.data} />}
        </div>
        <p className="text-xs text-muted">Totals since this API process started. Timeouts count toward server errors. In flight includes this metrics request.</p>
      </section>
      {analytics.error && <p role="alert" className="text-sm text-danger">Analytics unavailable — {analytics.error}</p>}
      <div className="grid gap-3 sm:grid-cols-3 lg:grid-cols-5">
        {Object.entries(analytics.data?.insights ?? {}).map(([k, v]) => (
          <div key={k} className="rounded-xl border border-border bg-surface p-4">
            <div className="text-[11px] text-muted">{k.replace(/_/g, " ")}</div>
            <div className="text-xl font-bold mt-1">{Number.isInteger(v) ? v : v.toFixed(1)}</div>
          </div>
        ))}
      </div>
      {inventory.error && <p role="alert" className="text-sm text-danger">Tool inventory unavailable — {inventory.error}</p>}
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
