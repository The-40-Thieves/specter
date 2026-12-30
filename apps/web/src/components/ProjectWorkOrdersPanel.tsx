"use client";

import { useEffect, useState } from "react";
import { extendedApi, type SectionCommentItem, type SnapshotItem, type WorkOrderItem } from "@/lib/api-extended";

export function ProjectWorkOrdersPanel({ projectId, artifactId }: { projectId: string; artifactId?: string }) {
  const [workOrders, setWorkOrders] = useState<WorkOrderItem[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [comments, setComments] = useState<SectionCommentItem[]>([]);
  const [layers, setLayers] = useState<string[][]>([]);
  const [woCode, setWoCode] = useState("WO-001");
  const [woTitle, setWoTitle] = useState("");
  const [commentBody, setCommentBody] = useState("");
  const [msg, setMsg] = useState<string | null>(null);

  async function refresh() {
    const [w, s] = await Promise.all([
      extendedApi.listWorkOrders(projectId).catch(() => ({ work_orders: [] })),
      extendedApi.listSnapshots(projectId).catch(() => ({ snapshots: [] })),
    ]);
    setWorkOrders(w.work_orders);
    setSnapshots(s.snapshots);
    if (artifactId) {
      const c = await extendedApi.listComments(artifactId).catch(() => ({ comments: [] }));
      setComments(c.comments);
    }
  }

  useEffect(() => {
    void refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [projectId, artifactId]);

  async function addWo(e: React.FormEvent) {
    e.preventDefault();
    if (!woTitle.trim()) return;
    await extendedApi.createWorkOrder(projectId, { code: woCode.trim(), title: woTitle.trim(), priority: "P1" });
    setWoTitle("");
    setMsg(`Saved ${woCode}`);
    await refresh();
  }

  async function planBatch() {
    const res = await extendedApi.batchPlanWorkOrders(projectId);
    setLayers(res.layers);
    setMsg(`Batch plan computed (${res.layers.length} layer(s), ${res.actionable_count} actionable).`);
  }

  async function createSnap() {
    const res = await extendedApi.createSnapshot(projectId);
    setMsg(`Created snapshot ${res.snapshot.semver} (${res.snapshot.ref_code})`);
    await refresh();
  }

  async function addComment(e: React.FormEvent) {
    e.preventDefault();
    if (!artifactId || !commentBody.trim()) return;
    await extendedApi.createComment(artifactId, { section_key: "general", kind: "comment", body: commentBody.trim() });
    setCommentBody("");
    await refresh();
  }

  return (
    <div className="space-y-6">
      {msg && <div className="rounded border border-ok/40 bg-ok/10 px-3 py-2 text-xs text-ok">{msg}</div>}

      <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">Work Orders ({workOrders.length})</h2>
          <button type="button" onClick={() => void planBatch()} className="rounded border border-accent/50 bg-accent/15 px-3 py-1 text-xs text-accent">
            Compute Batch Layers
          </button>
        </div>
        <form onSubmit={addWo} className="flex flex-wrap gap-2">
          <input value={woCode} onChange={(e) => setWoCode(e.target.value)} className="w-24 rounded border border-border bg-elevated px-2 py-1.5 text-xs" placeholder="WO-001" />
          <input value={woTitle} onChange={(e) => setWoTitle(e.target.value)} className="flex-1 min-w-48 rounded border border-border bg-elevated px-2 py-1.5 text-xs" placeholder="Work order title..." />
          <button type="submit" className="rounded bg-accent px-3 py-1.5 text-xs font-semibold text-black">Add WO</button>
        </form>
        {layers.length > 0 && (
          <div className="rounded border border-border bg-elevated p-2.5 text-xs">
            Execution Layers: {layers.map((l, i) => `L${i}: [${l.join(", ")}]`).join(" → ")}
          </div>
        )}
        <div className="space-y-1.5">
          {workOrders.map((w) => (
            <div key={w.id} className="flex flex-wrap items-center justify-between gap-2 rounded border border-border bg-elevated px-3 py-2 text-xs">
              <span><strong>{w.code}</strong> · {w.title} <span className="text-muted">({w.priority})</span></span>
              <select
                value={w.status}
                onChange={(e) => void extendedApi.updateWorkOrderStatus(w.id, e.target.value).then(refresh)}
                className="rounded border border-border bg-surface px-2 py-0.5 text-[11px]"
              >
                <option value="open">open</option>
                <option value="in_progress">in_progress</option>
                <option value="in_review">in_review</option>
                <option value="completed">completed</option>
                <option value="blocked">blocked</option>
              </select>
            </div>
          ))}
        </div>
      </section>

      <div className="grid gap-6 lg:grid-cols-2">
        <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-semibold">Semver Context Snapshots ({snapshots.length})</h2>
            <button type="button" onClick={() => void createSnap()} className="rounded bg-accent px-3 py-1 text-xs font-semibold text-black">
              Save Snapshot
            </button>
          </div>
          <ul className="space-y-1.5 text-xs">
            {snapshots.map((s) => (
              <li key={s.id} className="flex items-center justify-between gap-2 rounded border border-border bg-elevated px-3 py-2">
                <span><strong>{s.semver}</strong> ({s.ref_code}) · <code className="text-muted">{s.canonical_sha256.slice(0, 10)}</code></span>
                <button type="button" onClick={() => void extendedApi.forkSnapshot(s.id).then(refresh)} className="text-accent hover:underline">Fork</button>
              </li>
            ))}
            {snapshots.length === 0 && <li className="text-muted">No immutable snapshots yet.</li>}
          </ul>
        </section>

        <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
          <h2 className="text-sm font-semibold">Artifact Comments ({comments.length})</h2>
          {artifactId ? (
            <form onSubmit={addComment} className="flex gap-2">
              <input value={commentBody} onChange={(e) => setCommentBody(e.target.value)} placeholder="Add clarification or review comment..." className="flex-1 rounded border border-border bg-elevated px-2 py-1.5 text-xs" />
              <button type="submit" className="rounded bg-accent px-3 py-1.5 text-xs font-semibold text-black">Post</button>
            </form>
          ) : (
            <p className="text-xs text-muted">Generate or select an artifact above to comment.</p>
          )}
          <ul className="space-y-1.5 text-xs">
            {comments.map((c) => (
              <li key={c.id} className="flex items-center justify-between gap-2 rounded border border-border bg-elevated px-3 py-2">
                <span className={c.resolved ? "line-through text-muted" : ""}>{c.body}</span>
                {!c.resolved && (
                  <button type="button" onClick={() => void extendedApi.resolveComment(c.id).then(refresh)} className="text-ok hover:underline">Resolve</button>
                )}
              </li>
            ))}
          </ul>
        </section>
      </div>
    </div>
  );
}
