"use client";

import type { Artifact } from "@/lib/api";

interface ArchOption {
  id: string;
  name: string;
  rationale?: string;
}

interface StageArtifactPanelProps {
  activeStage: string;
  currentArtifact: Artifact | undefined;
  archOptions: ArchOption[];
  selectedOption: string;
  setSelectedOption: (id: string) => void;
  rationale: string;
  setRationale: (val: string) => void;
  busy: boolean;
  onEvaluate: () => Promise<void>;
  onGate: (decision: "approved" | "rejected") => Promise<void>;
}

export function StageArtifactPanel({
  activeStage,
  currentArtifact,
  archOptions,
  selectedOption,
  setSelectedOption,
  rationale,
  setRationale,
  busy,
  onEvaluate,
  onGate,
}: StageArtifactPanelProps) {
  if (!currentArtifact) {
    return (
      <div className="rounded-xl border border-dashed border-border bg-surface p-8 text-center text-sm text-muted">
        No artifact for <strong>{activeStage}</strong> yet. Generate one above.
      </div>
    );
  }

  return (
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
              const picked = (selectedOption || currentArtifact.selected_option_id) === opt.id;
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
  );
}
