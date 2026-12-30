"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { api, type HealthInfo, type Project } from "@/lib/api";

const PREVIEW_TABS = [
  { key: "intent", label: "Intent Profile", body: "Structured business intent, goals, non-goals, data classification, and pre-flight constraints before any code is generated." },
  { key: "prd", label: "PRD-Spec", body: "Unified spec with security controls, Postgres 17 FORCE RLS isolation, SpecterVeil rules, outbound allowlists, and audit retention." },
  { key: "arch", label: "Architecture", body: "Multi-option trade-off matrix with ADR rationale, blast-radius rules, and explicit human selection required before downstream generation." },
  { key: "stories", label: "Work Orders", body: "Dependency-layered Work Orders (WO-XXX) ready for parallel coding-agent execution via Claude Code, Codex, Grok Build, or Hermes Agent." },
];

export default function HomePage() {
  const [projects, setProjects] = useState<Project[]>([]);
  const [health, setHealth] = useState<HealthInfo | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState("intent");

  const [name, setName] = useState("");
  const [slug, setSlug] = useState("");
  const [slugEdited, setSlugEdited] = useState(false);
  const [journey, setJourney] = useState("new_build");
  const [creating, setCreating] = useState(false);

  async function refresh() {
    setLoading(true);
    setError(null);
    try {
      const [h, p] = await Promise.all([api.health(), api.listProjects()]);
      setHealth(h);
      setProjects(p.projects);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load Specter API");
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void refresh();
  }, []);

  async function onCreate(e: React.FormEvent) {
    e.preventDefault();
    if (!name.trim() || !slug.trim()) return;
    setCreating(true);
    setError(null);
    try {
      await api.createProject({ name: name.trim(), slug: slug.trim(), description: "", journey_type: journey });
      setName("");
      setSlug("");
      setSlugEdited(false);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create project");
    } finally {
      setCreating(false);
    }
  }

  const activePreview = PREVIEW_TABS.find((t) => t.key === tab) ?? PREVIEW_TABS[0];

  return (
    <div className="space-y-8">
      <section className="rounded-2xl border border-border bg-gradient-to-br from-surface to-elevated p-6 sm:p-8">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="max-w-2xl space-y-2">
            <span className="inline-block rounded-full border border-accent/40 bg-accent/10 px-3 py-0.5 text-xs font-medium text-accent">
              Specter · Secure AI Software Factory
            </span>
            <h1 className="text-3xl sm:text-4xl font-bold tracking-tight">
              Governed Software Delivery. From Specification to Signed Production.
            </h1>
            <p className="text-sm text-muted">
              Spec-first, SpecterVeil-protected, policy-gated, and cryptographically signed delivery across Claude Code, OpenAI Codex/ChatGPT, Grok Build, Hermes Agent, and Antigravity.
            </p>
          </div>
          {health && (
            <div className="rounded-lg border border-ok/30 bg-ok/10 px-3 py-2 text-xs">
              <div className="font-semibold text-ok">Control Plane Online</div>
              <div className="text-muted">LLM: {health.llm_provider} / {health.llm_model}</div>
              <div className="text-muted">Key: {health.ed25519_key_id}</div>
            </div>
          )}
        </div>

        <div className="mt-6 grid gap-3 sm:grid-cols-3">
          {[
            { t: "Build Something New", d: "Assessment -> Intent -> PRD-Spec -> Architecture -> Work Orders -> Delivery", j: "new_build" },
            { t: "Modernize Legacy Code", d: "8D SpecterScore, NIST CSF 2.0, PQC scan, 28 templates, Knowledge Graph", j: "modernization" },
            { t: "Migrate Database", d: "6-stage guided Sybase/SQL Server/Oracle/MySQL/Snowflake -> PG17", j: "db_migration" },
          ].map((card) => (
            <button
              key={card.j}
              type="button"
              onClick={() => setJourney(card.j)}
              className={`text-left rounded-xl border p-4 transition-colors ${
                journey === card.j ? "border-accent bg-accent/10" : "border-border bg-surface hover:border-accent/50"
              }`}
            >
              <div className="font-semibold text-sm">{card.t}</div>
              <div className="mt-1 text-xs text-muted">{card.d}</div>
            </button>
          ))}
        </div>
      </section>

      <section className="rounded-xl border border-border bg-surface p-5">
        <h2 className="text-sm font-semibold mb-3">Pipeline Stage Outputs</h2>
        <div className="flex flex-wrap gap-2 mb-3">
          {PREVIEW_TABS.map((t) => (
            <button
              key={t.key}
              type="button"
              onClick={() => setTab(t.key)}
              className={`rounded-md px-3 py-1.5 text-xs border transition-colors ${
                tab === t.key ? "bg-accent text-black border-accent font-medium" : "border-border bg-elevated text-muted hover:text-ink"
              }`}
            >
              {t.label}
            </button>
          ))}
        </div>
        <p className="text-sm text-muted rounded-lg border border-border bg-elevated p-4">{activePreview.body}</p>
      </section>

      <section className="grid gap-6 lg:grid-cols-3">
        <div className="lg:col-span-2 rounded-xl border border-border bg-surface p-5">
          <div className="flex items-center justify-between mb-4">
            <h2 className="text-lg font-semibold">Projects</h2>
            <span className="text-xs text-muted">{projects.length} total</span>
          </div>
          {error && <div className="mb-3 rounded-lg border border-danger/40 bg-danger/10 p-3 text-xs text-danger">{error}</div>}
          {loading ? (
            <div className="space-y-2 animate-pulse">
              <div className="h-12 rounded bg-elevated" />
              <div className="h-12 rounded bg-elevated" />
            </div>
          ) : projects.length === 0 ? (
            <div className="rounded-lg border border-dashed border-border p-8 text-center text-sm text-muted">
              No projects yet. Create your first governed project on the right.
            </div>
          ) : (
            <div className="space-y-2">
              {projects.map((p) => (
                <Link
                  key={p.id}
                  href={`/projects/${p.id}`}
                  className="flex items-center justify-between rounded-lg border border-border bg-elevated px-4 py-3 hover:border-accent/50 transition-colors"
                >
                  <div>
                    <div className="font-medium text-sm">{p.name}</div>
                    <div className="text-xs text-muted">{p.slug} · {p.journey_type}</div>
                  </div>
                  <span className="text-xs text-accent">Open →</span>
                </Link>
              ))}
            </div>
          )}
        </div>

        <form onSubmit={onCreate} className="rounded-xl border border-border bg-surface p-5 space-y-3 h-fit">
          <h2 className="text-lg font-semibold">New Project</h2>
          <label className="block text-xs text-muted">
            Name
            <input
              required
              value={name}
              onChange={(e) => {
                setName(e.target.value);
                if (!slugEdited) setSlug(e.target.value.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, ""));
              }}
              className="mt-1 w-full rounded-md border border-border bg-elevated px-3 py-2 text-sm text-ink"
              placeholder="Payments Modernization"
            />
          </label>
          <label className="block text-xs text-muted">
            Slug
            <input
              required
              value={slug}
              onChange={(e) => {
                setSlugEdited(e.target.value.length > 0);
                setSlug(e.target.value);
              }}
              className="mt-1 w-full rounded-md border border-border bg-elevated px-3 py-2 text-sm text-ink"
              placeholder="payments-modernization"
            />
          </label>
          <label className="block text-xs text-muted">
            Journey
            <select
              value={journey}
              onChange={(e) => setJourney(e.target.value)}
              className="mt-1 w-full rounded-md border border-border bg-elevated px-3 py-2 text-sm text-ink"
            >
              <option value="new_build">New Build</option>
              <option value="modernization">Modernize Legacy Code</option>
              <option value="db_migration">Database Migration</option>
            </select>
          </label>
          <button
            type="submit"
            disabled={creating}
            className="w-full rounded-md bg-accent px-4 py-2 text-sm font-semibold text-black hover:opacity-90 disabled:opacity-50"
          >
            {creating ? "Creating..." : "Create Project"}
          </button>
        </form>
      </section>
    </div>
  );
}
