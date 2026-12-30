"use client";

import { useState } from "react";
import type {
  AgentConfigStatus,
  EcosystemTemplateConfig,
  IdeClientConfig,
} from "@/lib/api-enterprise";

type TransportMode = "stdio" | "http";

interface IdeConnectPanelProps {
  serverExe: string;
  remoteMcpUrl: string;
  clients: IdeClientConfig[];
  ecosystemTemplates: EcosystemTemplateConfig[];
  statuses: AgentConfigStatus[];
}

export function IdeConnectPanel({
  serverExe,
  remoteMcpUrl,
  clients,
  ecosystemTemplates,
  statuses,
}: IdeConnectPanelProps) {
  const [mode, setMode] = useState<TransportMode>("stdio");
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [copyError, setCopyError] = useState<string | null>(null);

  async function copyText(id: string, text: string) {
    setCopyError(null);
    try {
      await navigator.clipboard.writeText(text);
      setCopiedId(id);
      window.setTimeout(() => {
        setCopiedId((prev) => (prev === id ? null : prev));
      }, 1800);
    } catch {
      setCopyError("Clipboard access denied — expand the snippet and copy manually.");
    }
  }

  return (
    <div className="space-y-6">
      <section className="rounded-xl border border-border bg-surface p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="font-semibold">AI Coding Agents &amp; Desktop Apps ({clients.length} Local Clients)</h2>
            <p className="text-xs text-muted mt-0.5 font-mono truncate max-w-2xl">
              {mode === "stdio" ? `stdio binary: ${serverExe}` : `Streamable HTTP endpoint: ${remoteMcpUrl}`}
            </p>
          </div>
          <div role="group" aria-label="MCP Transport Mode" className="inline-flex rounded-lg border border-border bg-elevated p-0.5 text-xs">
            <button
              type="button"
              aria-pressed={mode === "stdio"}
              onClick={() => setMode("stdio")}
              className={`rounded-md px-3 py-1.5 font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent ${
                mode === "stdio" ? "bg-accent text-black" : "text-muted hover:text-foreground"
              }`}
            >
              Local Stdio
            </button>
            <button
              type="button"
              aria-pressed={mode === "http"}
              onClick={() => setMode("http")}
              className={`rounded-md px-3 py-1.5 font-medium transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent ${
                mode === "http" ? "bg-accent text-black" : "text-muted hover:text-foreground"
              }`}
            >
              Remote SaaS (/mcp)
            </button>
          </div>
        </div>

        {copyError && (
          <div role="alert" className="rounded border border-danger/40 bg-danger/10 p-2.5 text-xs text-danger">
            {copyError}
          </div>
        )}

        <div className="grid gap-3 md:grid-cols-2">
          {clients.map((c) => {
            const st = statuses.find((s) => s.client === c.id);
            const invalid = Boolean(st?.exists && st.valid_syntax === false);
            const registered = Boolean(st?.specter_registered && !invalid);
            const snippet = mode === "stdio" ? c.stdio_config : c.http_config;
            const copyKey = `${c.id}-${mode}`;
            return (
              <div key={c.id} className="rounded-lg border border-border bg-elevated p-4 space-y-2 text-xs">
                <div className="flex justify-between items-center gap-2">
                  <span className="font-semibold text-sm">{c.name}</span>
                  <span
                    className={
                      invalid
                        ? "text-danger font-semibold"
                        : registered
                          ? "text-ok font-semibold"
                          : st?.exists
                            ? "text-warn"
                            : "text-muted"
                    }
                  >
                    {invalid
                      ? "INVALID_SYNTAX"
                      : registered
                        ? "REGISTERED"
                        : st?.exists
                          ? "not registered"
                          : "not installed"}
                  </span>
                </div>
                {invalid && st?.syntax_error && (
                  <div className="rounded border border-danger/30 bg-danger/10 px-2 py-1 text-[11px] text-danger">
                    {st.syntax_error}
                  </div>
                )}
                {c.config_path && <div className="font-mono text-muted truncate">{c.config_path}</div>}
                {mode === "stdio" && c.command && (
                  <code className="block rounded bg-surface p-2 text-[11px] overflow-x-auto">{c.command}</code>
                )}
                <div className="flex items-center justify-between gap-2 pt-1">
                  <details className="flex-1 min-w-0">
                    <summary className="cursor-pointer text-muted hover:text-foreground select-none">
                      View {mode === "stdio" ? "stdio" : "HTTP"} snippet
                    </summary>
                    <pre className="mt-2 rounded bg-surface p-2 text-[11px] overflow-x-auto whitespace-pre-wrap break-all">
                      {snippet}
                    </pre>
                  </details>
                  <button
                    type="button"
                    onClick={() => void copyText(copyKey, snippet)}
                    className="shrink-0 rounded border border-border bg-surface px-2.5 py-1 text-[11px] font-medium hover:border-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                  >
                    {copiedId === copyKey ? "Copied" : "Copy Config"}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </section>

      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <div className="flex items-center justify-between gap-2">
          <h2 className="font-semibold">Ecosystem Templates ({ecosystemTemplates.length})</h2>
          <span className="text-xs text-muted">
            Copy-paste configs for {mode === "stdio" ? "local stdio" : "remote SaaS /mcp"}
          </span>
        </div>
        <div className="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
          {ecosystemTemplates.map((t) => {
            const snippet = mode === "stdio" ? t.stdio_config : t.http_config;
            const copyKey = `eco-${t.id}-${mode}`;
            return (
              <div key={t.id} className="rounded-lg border border-border bg-elevated p-4 space-y-2 text-xs">
                <div className="flex items-center justify-between gap-2">
                  <span className="font-semibold text-sm">{t.name}</span>
                  <span className="rounded bg-surface px-1.5 py-0.5 font-mono text-[10px] uppercase text-muted">
                    {t.format}
                  </span>
                </div>
                <div className="font-mono text-muted truncate">{t.config_path}</div>
                <div className="flex items-center justify-between gap-2 pt-1">
                  <details className="flex-1 min-w-0">
                    <summary className="cursor-pointer text-muted hover:text-foreground select-none">
                      Preview snippet
                    </summary>
                    <pre className="mt-2 rounded bg-surface p-2 text-[11px] overflow-x-auto whitespace-pre-wrap break-all">
                      {snippet}
                    </pre>
                  </details>
                  <button
                    type="button"
                    onClick={() => void copyText(copyKey, snippet)}
                    className="shrink-0 rounded border border-border bg-surface px-2.5 py-1 text-[11px] font-medium hover:border-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                  >
                    {copiedId === copyKey ? "Copied" : "Copy Config"}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}
