"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { useParams } from "next/navigation";
import { api, type DbMigrationPlan } from "@/lib/api";

const SAMPLE_MSSQL = `CREATE TABLE Orders (
  OrderId UNIQUEIDENTIFIER PRIMARY KEY,
  CustomerName NVARCHAR(120) NOT NULL,
  TotalAmount MONEY NOT NULL,
  CreatedAt DATETIME NOT NULL,
  IsPaid BIT NOT NULL
);`;

export default function DbMigrationPage() {
  const { id: projectId } = useParams<{ id: string }>();
  const [sql, setSql] = useState(SAMPLE_MSSQL);
  const [dialect, setDialect] = useState("mssql");
  const [plans, setPlans] = useState<DbMigrationPlan[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function load() {
    try {
      const res = await api.listDbPlans(projectId);
      setPlans(res.plans);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load migration plans");
    }
  }

  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [projectId]);

  async function onPlan(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await api.createDbPlan(projectId, sql, dialect);
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "SQL planning failed");
    } finally {
      setBusy(false);
    }
  }

  async function onDryRun(planId: string) {
    setBusy(true);
    setError(null);
    try {
      await api.dryRunDbPlan(planId);
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Dry-run failed");
    } finally {
      setBusy(false);
    }
  }

  const latest = plans[0];

  return (
    <div className="space-y-6">
      <div>
        <p className="text-xs text-muted">
          <Link href={`/projects/${projectId}`} className="hover:text-ink">
            Pipeline Studio
          </Link>{" "}
          / Database Migration
        </p>
        <h1 className="text-2xl font-semibold mt-1">Database Migration Planner (sqlparser-rs)</h1>
      </div>

      <form onSubmit={(e) => void onPlan(e)} className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <div className="flex flex-wrap items-center gap-3">
          <label htmlFor="sql-dialect" className="text-xs text-muted">
            Source Dialect
          </label>
          <select
            id="sql-dialect"
            value={dialect}
            onChange={(e) => setDialect(e.target.value)}
            className="rounded-md border border-border bg-canvas px-3 py-1.5 text-sm"
          >
            <option value="mssql">MSSQL / T-SQL / Sybase</option>
            <option value="mysql">MySQL / MariaDB</option>
            <option value="postgres">PostgreSQL</option>
            <option value="snowflake">Snowflake</option>
            <option value="sqlite">SQLite</option>
            <option value="ansi">ANSI SQL</option>
          </select>
        </div>
        <textarea
          value={sql}
          onChange={(e) => setSql(e.target.value)}
          rows={7}
          className="w-full rounded-md border border-border bg-canvas px-3 py-2 text-xs font-mono"
        />
        <button
          type="submit"
          disabled={busy}
          className="rounded-md bg-accent text-canvas px-4 py-2 text-sm font-semibold disabled:opacity-50"
        >
          {busy ? "Analyzing…" : "Analyze & Generate Postgres 17 DDL"}
        </button>
      </form>

      {error && (
        <div role="alert" className="rounded-lg border border-danger/50 bg-danger/10 p-3 text-sm">
          {error}
        </div>
      )}

      {latest && (
        <div className="space-y-6">
          <div className="rounded-xl border border-border bg-surface p-4 grid gap-2 sm:grid-cols-6 text-xs">
            {["Overview", "Validate", "Discover", "Deploy & Migrate", "Report", "Complete"].map((lbl, idx) => (
              <div key={lbl} className={`rounded border p-2 text-center ${idx < 3 || (idx === 3 && latest.dry_run_status === "passed") ? "border-ok/40 bg-ok/10 text-ok" : "border-border bg-elevated text-muted"}`}>
                <div className="font-semibold">{idx + 1}. {lbl}</div>
              </div>
            ))}
          </div>
        <div className="grid gap-6 lg:grid-cols-2">
          <div className="rounded-xl border border-border bg-surface p-5 space-y-3">
            <div className="flex items-center justify-between gap-2">
              <h2 className="text-sm font-semibold">Generated PostgreSQL 17 DDL</h2>
              <button
                type="button"
                disabled={busy}
                onClick={() => void onDryRun(latest.id)}
                className="rounded-md bg-ok text-canvas px-3 py-1.5 text-xs font-semibold"
              >
                Dry-Run ({latest.dry_run_status})
              </button>
            </div>
            <pre className="rounded border border-border bg-canvas p-3 text-xs overflow-x-auto">
              {latest.generated_ddl}
            </pre>
            <h3 className="text-xs font-semibold text-muted uppercase">Rollback DDL</h3>
            <pre className="rounded border border-border bg-canvas p-3 text-xs overflow-x-auto">
              {latest.rollback_ddl}
            </pre>
          </div>
          <div className="rounded-xl border border-border bg-surface p-5 space-y-3">
            <h2 className="text-sm font-semibold">
              Migration Risks ({latest.diff_risks_json.length})
            </h2>
            <ul className="space-y-2 text-xs">
              {latest.diff_risks_json.map((r, i) => (
                <li key={i} className="rounded-lg border border-border bg-canvas p-3">
                  <div className="flex justify-between gap-2 font-semibold">
                    <span>{r.code}</span>
                    <span className="uppercase text-warn">{r.severity}</span>
                  </div>
                  <p className="mt-1">{r.message}</p>
                  <p className="text-muted mt-1">{r.recommendation}</p>
                </li>
              ))}
            </ul>
          </div>
        </div>
        </div>
      )}
    </div>
  );
}
