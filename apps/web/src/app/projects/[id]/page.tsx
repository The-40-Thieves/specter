"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { useParams } from "next/navigation";
import { ProjectWorkOrdersPanel } from "@/components/ProjectWorkOrdersPanel";
import { extendedApi } from "@/lib/api-extended";
import {
  api,
  type Artifact,
  type CommitProvenance,
  type ExternalLinkItem,
  type PolicyVerdict,
  type Project,
} from "@/lib/api";

const STAGES = [
  "assessment",
  "intent",
  "brd",
  "prd",
  "prd_spec",
  "architecture",
  "ui_design",
  "user_stories",
  "qa_tests",
  "app_context",
] as const;

export default function ProjectPipelinePage() {
  const params = useParams<{ id: string }>();
  const projectId = params.id;

  const [project, setProject] = useState<Project | null>(null);
  const [artifacts, setArtifacts] = useState<Artifact[]>([]);
  const [activeStage, setActiveStage] = useState<string>("intent");
  const [prompt, setPrompt] = useState("");
  const [selectedOption, setSelectedOption] = useState("");
  const [rationale, setRationale] = useState("");
  const [verdict, setVerdict] = useState<PolicyVerdict | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [contextSnap, setContextSnap] = useState<{ snapshot_sha256: string; markdown: string } | null>(null);
  const [commits, setCommits] = useState<CommitProvenance[]>([]);
  const [extLinks, setExtLinks] = useState<ExternalLinkItem[]>([]);
  const [storyId, setStoryId] = useState("SPEC-001");
  const [agentName, setAgentName] = useState("antigravity");
  const [sessionId, setSessionId] = useState("");
  const [commitSha, setCommitSha] = useState("");
  const [repoRef, setRepoRef] = useState("suavecito585/specter");
  const [ghOwner, setGhOwner] = useState("suavecito585");
  const [ghRepo, setGhRepo] = useState("specter");
  const [linTeam, setLinTeam] = useState("ENG");
  const [linTitle, setLinTitle] = useState("");

  async function refresh() {
    setError(null);
    try {
      const [p, a, c, cp, el] = await Promise.all([
        api.getProject(projectId),
        api.listArtifacts(projectId),
        api.getAppContext(projectId),
        api.listCommitProvenance(projectId),
        api.listExternalLinks(projectId),
      ]);
      setProject(p);
      setArtifacts(a.artifacts);
      setContextSnap(c);
      setCommits(cp.records);
      setExtLinks(el.links);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load project pipeline");
    }
  }

  useEffect(() => {
    void refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [projectId]);

  const currentArtifact = artifacts.find((a) => a.stage === activeStage);
  const archOptions = Array.isArray(currentArtifact?.content_json?.options)
    ? (currentArtifact.content_json.options as Array<{
        id: string;
        name: string;
        rationale?: string;
        pros?: string[];
        cons?: string[];
      }>)
    : [];

  async function onGenerate() {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await api.generateStage(projectId, {
        stage: activeStage,
        prompt: prompt || project?.description || `Generate ${activeStage} specification`,
      });
      setNotice(`Generated new draft for stage '${activeStage}'.`);
      await refresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Generation failed");
    } finally {
      setBusy(false);
    }
  }

  async function onEvaluate() {
    if (!currentArtifact) return;
    setBusy(true);
    setError(null);
    try {
      const res = await api.evaluateArtifact(currentArtifact.id);
      setVerdict(res.verdict);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Policy evaluation failed");
    } finally {
      setBusy(false);
    }
  }

  async function onGate(decision: "approved" | "rejected") {
    if (!currentArtifact) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const res = await api.decideGate(currentArtifact.id, {
        decision,
        selected_option_id:
          activeStage === "architecture"
            ? selectedOption || currentArtifact.selected_option_id || archOptions[0]?.id
            : undefined,
        rationale,
      });
      setVerdict(res.verdict);
      setNotice(`Gate ${decision.toUpperCase()} — Ed25519 DSSE attestation recorded.`);
      await refresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Gate decision failed");
    } finally {
      setBusy(false);
    }
  }

  async function onRecordCommit(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await api.recordCommitProvenance(projectId, {
        story_id: storyId.trim(),
        agent_name: agentName.trim(),
        external_session_id: sessionId.trim() || `sess-${Date.now()}`,
        repo_ref: repoRef.trim(),
        commit_sha: commitSha.trim(),
        files_touched: [],
      });
      setCommitSha("");
      setNotice("Signed delivery provenance recorded linking story → agent session → commit.");
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to record provenance");
    } finally {
      setBusy(false);
    }
  }

  async function onSyncGitHub() {
    setBusy(true);
    setError(null);
    try {
      const r = await api.syncGitHub(projectId, ghOwner, ghRepo);
      setNotice(`GitHub sync ${r.link.sync_status}: ${r.link.external_id}`);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "GitHub sync failed");
    } finally {
      setBusy(false);
    }
  }

  async function onSyncLinear() {
    setBusy(true);
    setError(null);
    try {
      const r = await api.syncLinear(
        projectId,
        linTeam,
        linTitle.trim() || `${project?.name ?? "Specter"} — Delivery Story`,
      );
      setLinTitle("");
      setNotice(`Linear sync ${r.link.sync_status}: ${r.link.external_id}`);
      await refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Linear sync failed");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p className="text-xs text-muted">
            <Link href="/" className="hover:text-ink">
              Projects
            </Link>{" "}
            / Pipeline Studio
          </p>
          <h1 className="text-2xl font-semibold mt-1">{project?.name ?? "Loading project…"}</h1>
        </div>
        <div className="flex gap-2 text-xs">
          <Link
            href={`/projects/${projectId}/modernization`}
            className="rounded-md border border-border bg-surface px-3 py-1.5 hover:border-accent"
          >
            SpecterScore™
          </Link>
          <Link
            href={`/projects/${projectId}/db-migration`}
            className="rounded-md border border-border bg-surface px-3 py-1.5 hover:border-accent"
          >
            DB Migration
          </Link>
        </div>
      </div>

      <nav aria-label="Pipeline stages" className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2">
        {STAGES.map((st) => {
          const art = artifacts.find((a) => a.stage === st);
          const isActive = st === activeStage;
          return (
            <button
              key={st}
              type="button"
              onClick={() => {
                setActiveStage(st);
                setVerdict(null);
              }}
              className={`rounded-lg border px-3 py-2 text-left transition-colors ${
                isActive
                  ? "border-accent bg-accent/15 text-ink"
                  : "border-border bg-surface text-muted hover:text-ink"
              }`}
            >
              <div className="text-xs font-semibold capitalize">{st.replace("_", " ")}</div>
              <div className="text-[11px] mt-0.5 uppercase">
                {art ? `${art.status} v${art.version}` : "empty"}
              </div>
            </button>
          );
        })}
      </nav>

      {error && (
        <div role="alert" className="rounded-lg border border-danger/50 bg-danger/10 p-3 text-sm">
          {error}
        </div>
      )}
      {notice && (
        <div role="status" className="rounded-lg border border-ok/50 bg-ok/10 p-3 text-sm text-ok">
          {notice}
        </div>
      )}

      <div className="grid gap-6 lg:grid-cols-3">
        <div className="lg:col-span-2 space-y-4">
          <div className="rounded-xl border border-border bg-surface p-5 space-y-3">
            <h2 className="text-sm font-semibold capitalize">
              Generate / Revise {activeStage.replace("_", " ")}
            </h2>
            <textarea
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              rows={3}
              placeholder="Provide intent, requirements, constraints, or compliance scope…"
              className="w-full rounded-md border border-border bg-canvas px-3 py-2 text-sm text-ink"
            />
            <button
              type="button"
              disabled={busy}
              onClick={() => void onGenerate()}
              className="rounded-md bg-accent text-canvas font-semibold px-4 py-2 text-sm disabled:opacity-50"
            >
              {busy ? "Working…" : `Generate ${activeStage.replace("_", " ")}`}
            </button>
          </div>

          {currentArtifact ? (
            <div className="rounded-xl border border-border bg-surface p-5 space-y-4">
              <div>
                <h3 className="font-semibold">{currentArtifact.title}</h3>
                <p className="text-xs text-muted mt-0.5">
                  v{currentArtifact.version} · status: <strong>{currentArtifact.status}</strong> ·
                  sha256: <code>{currentArtifact.content_sha256.slice(0, 16)}…</code>
                </p>
              </div>

              {archOptions.length > 0 && (
                <div className="space-y-2">
                  <div className="text-xs font-semibold text-muted uppercase">
                    Architecture Trade-Off Options (select one to approve)
                  </div>
                  <div className="grid gap-3 md:grid-cols-3">
                    {archOptions.map((opt) => {
                      const picked =
                        (selectedOption || currentArtifact.selected_option_id) === opt.id;
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          onClick={() => setSelectedOption(opt.id)}
                          className={`text-left rounded-lg border p-3 transition-colors ${
                            picked ? "border-accent bg-accent/10" : "border-border bg-canvas"
                          }`}
                        >
                          <div className="text-sm font-semibold">{opt.name}</div>
                          <p className="text-xs text-muted mt-1">{opt.rationale}</p>
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}

              <pre className="rounded-lg border border-border bg-canvas p-3 text-xs overflow-x-auto whitespace-pre-wrap">
                {currentArtifact.content_md}
              </pre>

              <div className="space-y-3 pt-2 border-t border-border">
                <input
                  value={rationale}
                  onChange={(e) => setRationale(e.target.value)}
                  placeholder="Approval / rejection rationale (recorded inside DSSE attestation)…"
                  className="w-full rounded-md border border-border bg-canvas px-3 py-2 text-sm text-ink"
                />
                <div className="flex flex-wrap gap-2">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void onEvaluate()}
                    className="rounded-md border border-border bg-elevated px-3 py-2 text-xs font-medium hover:border-accent"
                  >
                    Run Regorus Policy Gate
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void onGate("approved")}
                    className="rounded-md bg-ok text-canvas px-4 py-2 text-xs font-semibold hover:opacity-90"
                  >
                    Approve &amp; Sign (Ed25519)
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => void onGate("rejected")}
                    className="rounded-md border border-danger/60 text-danger px-3 py-2 text-xs font-medium hover:bg-danger/10"
                  >
                    Reject
                  </button>
                </div>
              </div>
            </div>
          ) : (
            <div className="rounded-xl border border-dashed border-border bg-surface p-8 text-center text-sm text-muted">
              No artifact for <strong>{activeStage}</strong> yet. Generate one above.
            </div>
          )}
        </div>

        <aside className="space-y-4">
          <div className="rounded-xl border border-border bg-surface p-4 space-y-2">
            <h2 className="text-sm font-semibold">Regorus Policy Verdict</h2>
            {verdict ? (
              <div className="space-y-2 text-xs">
                <div className={verdict.passed ? "text-ok font-semibold" : "text-danger font-semibold"}>
                  {verdict.passed ? "PASS — Gate Eligible" : "DENY — Violations Found"}
                </div>
                {verdict.violations.length > 0 && (
                  <ul className="list-disc pl-4 text-danger space-y-1">
                    {verdict.violations.map((v, i) => (
                      <li key={i}>{v}</li>
                    ))}
                  </ul>
                )}
                {verdict.warnings.length > 0 && (
                  <ul className="list-disc pl-4 text-warn space-y-1">
                    {verdict.warnings.map((w, i) => (
                      <li key={i}>{w}</li>
                    ))}
                  </ul>
                )}
                <p className="text-muted break-all">
                  Bundle: <code>{verdict.pack_bundle_sha256.slice(0, 16)}…</code>
                </p>
              </div>
            ) : (
              <p className="text-xs text-muted">Run the policy gate or approve to inspect OPA Rego v1 verdicts.</p>
            )}
          </div>

          <div className="rounded-xl border border-border bg-surface p-4 space-y-2">
            <h2 className="text-sm font-semibold">Frozen App Context</h2>
            {contextSnap ? (
              <>
                <p className="text-[11px] text-muted break-all">
                  Digest: <code>{contextSnap.snapshot_sha256.slice(0, 20)}…</code>
                </p>
                <pre className="rounded border border-border bg-canvas p-2 text-[11px] whitespace-pre-wrap max-h-64 overflow-y-auto">
                  {contextSnap.markdown}
                </pre>
              </>
            ) : (
              <p className="text-xs text-muted">Loading snapshot…</p>
            )}
          </div>
        </aside>
      </div>

      <section className="grid gap-6 lg:grid-cols-2">
        <div className="rounded-xl border border-border bg-surface p-5 space-y-4">
          <h2 className="text-sm font-semibold">Agent Session → Commit Provenance</h2>
          <form onSubmit={(e) => void onRecordCommit(e)} className="grid gap-2 sm:grid-cols-2">
            <input value={storyId} onChange={(e) => setStoryId(e.target.value)} placeholder="Story ID (SPEC-001)" className="rounded-md border border-border bg-canvas px-3 py-1.5 text-xs" />
            <input value={agentName} onChange={(e) => setAgentName(e.target.value)} placeholder="Agent (antigravity / claude-code)" className="rounded-md border border-border bg-canvas px-3 py-1.5 text-xs" />
            <input value={sessionId} onChange={(e) => setSessionId(e.target.value)} placeholder="Session ID" className="rounded-md border border-border bg-canvas px-3 py-1.5 text-xs" />
            <input value={repoRef} onChange={(e) => setRepoRef(e.target.value)} placeholder="owner/repo" className="rounded-md border border-border bg-canvas px-3 py-1.5 text-xs" />
            <input value={commitSha} onChange={(e) => setCommitSha(e.target.value)} required placeholder="Git commit SHA" className="sm:col-span-2 rounded-md border border-border bg-canvas px-3 py-1.5 text-xs font-mono" />
            <button type="submit" disabled={busy} className="sm:col-span-2 rounded-md bg-accent text-canvas py-1.5 text-xs font-semibold disabled:opacity-50">
              Sign Delivery Attestation (Ed25519 DSSE)
            </button>
          </form>
          {commits.length > 0 && (
            <ul className="space-y-1.5 text-xs">
              {commits.slice(0, 6).map((c) => (
                <li key={c.id} className="rounded border border-border bg-canvas px-3 py-2 flex justify-between gap-2">
                  <span>
                    <strong>{c.story_id}</strong> · {c.agent_name} · <code>{c.commit_sha.slice(0, 10)}</code>
                  </span>
                  <span className="text-ok">DSSE</span>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div className="rounded-xl border border-border bg-surface p-5 space-y-4">
          <h2 className="text-sm font-semibold">GitHub &amp; Linear Sync</h2>
          <div className="flex flex-wrap gap-2">
            <input value={ghOwner} onChange={(e) => setGhOwner(e.target.value)} placeholder="owner" className="w-28 rounded-md border border-border bg-canvas px-2 py-1.5 text-xs" />
            <input value={ghRepo} onChange={(e) => setGhRepo(e.target.value)} placeholder="repo" className="flex-1 rounded-md border border-border bg-canvas px-2 py-1.5 text-xs" />
            <button type="button" disabled={busy} onClick={() => void onSyncGitHub()} className="rounded-md border border-border bg-elevated px-3 py-1.5 text-xs font-medium hover:border-accent">
              Sync GitHub
            </button>
          </div>
          <div className="flex flex-wrap gap-2">
            <input value={linTeam} onChange={(e) => setLinTeam(e.target.value)} placeholder="Team" className="w-20 rounded-md border border-border bg-canvas px-2 py-1.5 text-xs" />
            <input value={linTitle} onChange={(e) => setLinTitle(e.target.value)} placeholder="Linear issue title" className="flex-1 rounded-md border border-border bg-canvas px-2 py-1.5 text-xs" />
            <button type="button" disabled={busy} onClick={() => void onSyncLinear()} className="rounded-md border border-border bg-elevated px-3 py-1.5 text-xs font-medium hover:border-accent">
              Push Linear
            </button>
          </div>
          {extLinks.length > 0 && (
            <ul className="space-y-1.5 text-xs">
              {extLinks.slice(0, 6).map((l) => (
                <li key={l.id} className="rounded border border-border bg-canvas px-3 py-2 flex justify-between gap-2">
                  <span>
                    <strong className="uppercase">{l.provider}</strong> · {l.external_id}
                  </span>
                  <span className="text-muted uppercase">{l.sync_status}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>

      {currentArtifact && (
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <span className="text-muted">Export active artifact:</span>
          {(["md", "json", "html", "csv"] as const).map((fmt) => (
            <a key={fmt} href={extendedApi.exportArtifactUrl(currentArtifact.id, fmt)} target="_blank" rel="noreferrer" className="rounded border border-border bg-elevated px-2.5 py-1 hover:border-accent">
              .{fmt}
            </a>
          ))}
        </div>
      )}

      <ProjectWorkOrdersPanel projectId={projectId} artifactId={currentArtifact?.id} />
    </div>
  );
}
