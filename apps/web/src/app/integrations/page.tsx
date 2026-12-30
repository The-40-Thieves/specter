"use client";

import { useEffect, useState } from "react";
import { enterpriseApi, type AgentConfigStatus, type ConnectorCatalogItem } from "@/lib/api-enterprise";
import { extendedApi } from "@/lib/api-extended";

export default function IntegrationsPage() {
  const [connectors, setConnectors] = useState<ConnectorCatalogItem[]>([]);
  const [ideClients, setIdeClients] = useState<Array<{ id: string; name: string; command?: string; config_path?: string }>>([]);
  const [statuses, setStatuses] = useState<AgentConfigStatus[]>([]);
  const [mcpCatalog, setMcpCatalog] = useState<Array<{ id: string; slug: string; name: string; transport: string; endpoint_or_cmd: string }>>([]);
  const [a2aAgents, setA2aAgents] = useState<Array<{ id: string; slug: string; name: string; agent_card_url: string; protocol_version: string }>>([]);
  const [runs, setRuns] = useState<Array<{ id: string; runner: string; status: string; branch_name: string | null; duration_ms: number }>>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void Promise.all([
      enterpriseApi.getConnectorCatalog(),
      enterpriseApi.getIdeConfigs(),
      enterpriseApi.localTools(),
      extendedApi.listMcpCatalog().catch(() => ({ entries: [] })),
      extendedApi.listA2aAgents().catch(() => ({ agents: [] })),
      enterpriseApi.listAgentRuns().catch(() => ({ runs: [] })),
    ])
      .then(([c, ide, lt, mc, a2a, ar]) => {
        setConnectors(c.connectors);
        setIdeClients(ide.clients);
        setStatuses(lt.toolchain.agent_configs);
        setMcpCatalog(mc.entries);
        setA2aAgents(a2a.agents);
        setRuns(ar.runs);
      })
      .catch((e) => setError(e instanceof Error ? e.message : "Failed to load integrations"));
  }, []);

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold">Integrations, Connectors &amp; Connect IDE</h1>
        <p className="text-sm text-muted">MCP registration across Claude Code/Desktop, Codex/ChatGPT, Grok Build, Hermes Agent, Gemini CLI, Cursor, VS Code, OpenCode, Windsurf, and Antigravity — plus 35+ enterprise connectors.</p>
      </div>
      {error && <div className="rounded border border-danger/40 bg-danger/10 p-3 text-xs text-danger">{error}</div>}
      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <h2 className="font-semibold">AI Coding Agents &amp; Desktop Apps (Live Status)</h2>
        <div className="grid gap-3 md:grid-cols-2">
          {ideClients.map((c) => {
            const st = statuses.find((s) => s.client === c.id);
            return (
              <div key={c.id} className="rounded-lg border border-border bg-elevated p-4 space-y-1 text-xs">
                <div className="flex justify-between items-center">
                  <span className="font-semibold text-sm">{c.name}</span>
                  <span className={st?.specter_registered ? "text-ok font-semibold" : "text-warn"}>
                    {st?.specter_registered ? "REGISTERED" : st?.exists ? "not registered" : "not installed"}
                  </span>
                </div>
                {c.config_path && <div className="font-mono text-muted truncate">{c.config_path}</div>}
                {c.command && <code className="block rounded bg-surface p-2 text-[11px] overflow-x-auto">{c.command}</code>}
              </div>
            );
          })}
        </div>
      </section>
      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <h2 className="font-semibold">Enterprise Connector Catalog ({connectors.length})</h2>
        <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
          {connectors.map((c) => (
            <div key={c.id} className="rounded-lg border border-border bg-elevated p-3 text-xs">
              <div className="flex justify-between">
                <span className="font-semibold">{c.name}</span>
                <span className={c.configured ? "text-ok" : "text-muted"}>{c.configured ? "env ready" : "unconfigured"}</span>
              </div>
              <div className="text-muted mt-0.5">{c.category} · {c.auth_mode}</div>
              <div className="font-mono text-[10px] text-muted mt-1">{c.allowlist_host}</div>
            </div>
          ))}
        </div>
      </section>
      <div className="grid gap-4 lg:grid-cols-3">
        <section className="rounded-xl border border-border bg-surface p-4 text-xs space-y-2">
          <h2 className="font-semibold text-sm">External MCP Catalog ({mcpCatalog.length})</h2>
          {mcpCatalog.length === 0 ? <p className="text-muted">No external catalog entries yet.</p> : mcpCatalog.map((m) => <div key={m.id} className="rounded bg-elevated p-2"><strong>{m.name}</strong> ({m.transport})</div>)}
        </section>
        <section className="rounded-xl border border-border bg-surface p-4 text-xs space-y-2">
          <h2 className="font-semibold text-sm">A2A Agents ({a2aAgents.length})</h2>
          {a2aAgents.length === 0 ? <p className="text-muted">No A2A agents registered yet.</p> : a2aAgents.map((a) => <div key={a.id} className="rounded bg-elevated p-2"><strong>{a.name}</strong> v{a.protocol_version}</div>)}
        </section>
        <section className="rounded-xl border border-border bg-surface p-4 text-xs space-y-2">
          <h2 className="font-semibold text-sm">Recent Agent Runs ({runs.length})</h2>
          {runs.length === 0 ? <p className="text-muted">No coding-agent runs recorded yet.</p> : runs.slice(0, 8).map((r) => <div key={r.id} className="rounded bg-elevated p-2 flex justify-between"><span>{r.runner} · {r.status}</span><span className="text-muted">{r.duration_ms}ms</span></div>)}
        </section>
      </div>
    </div>
  );
}
