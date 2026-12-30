"use client";

import { useEffect, useState } from "react";
import { api, type AuditEntry, type ChainReport, type PasskeyCredential } from "@/lib/api";

export default function GovernancePage() {
  const [packs, setPacks] = useState<Array<{ name: string; package: string; version: string; sha256: string; rego_source: string }>>([]);
  const [entries, setEntries] = useState<AuditEntry[]>([]);
  const [passkeys, setPasskeys] = useState<PasskeyCredential[]>([]);
  const [report, setReport] = useState<ChainReport | null>(null);
  const [credId, setCredId] = useState("");
  const [pubHex, setPubHex] = useState("");
  const [label, setLabel] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function load() {
    setError(null);
    try {
      const [p, l, k] = await Promise.all([
        api.listPolicies(),
        api.listLedger(),
        api.listPasskeys(),
      ]);
      setPacks(p.packs);
      setEntries(l.entries);
      setPasskeys(k.credentials);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load governance data");
    }
  }

  useEffect(() => {
    void load();
  }, []);

  async function onVerify() {
    setError(null);
    try {
      const r = await api.verifyLedger();
      setReport(r);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Ledger verification failed");
    }
  }

  async function onRegisterPasskey(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    setNotice(null);
    try {
      await api.registerPasskey({
        credential_id: credId.trim(),
        public_key_hex: pubHex.trim(),
        algorithm: "ed25519",
        label: label.trim() || "Hardware Passkey",
      });
      setCredId("");
      setPubHex("");
      setLabel("");
      setNotice("Passkey credential registered for HITL gate signing.");
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Passkey registration failed");
    }
  }

  return (
    <div className="space-y-8">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold">Governance, Policies &amp; Provenance Ledger</h1>
          <p className="text-sm text-muted mt-1">
            Regorus OPA Rego v1 policy packs, WebAuthn Passkey HITL credentials, Streamable HTTP{" "}
            <code>/mcp</code>, and append-only hash-chained audit trail.
          </p>
        </div>
        <button
          type="button"
          onClick={() => void onVerify()}
          className="rounded-md bg-ok text-canvas px-4 py-2 text-sm font-semibold"
        >
          Verify Ledger Hash Chain
        </button>
      </div>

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

      {report && (
        <div
          role="status"
          className={`rounded-xl border p-4 text-sm ${
            report.valid
              ? "border-ok/60 bg-ok/10 text-ok"
              : "border-danger/60 bg-danger/10 text-danger"
          }`}
        >
          <strong>{report.valid ? "CHAIN VALID" : "CHAIN BROKEN"}</strong> · Checked{" "}
          {report.entries_checked} entries · Head:{" "}
          <code>{report.head_hash.slice(0, 20)}…</code>
          {report.reason ? ` — ${report.reason}` : ""}
        </div>
      )}

      <section className="grid gap-6 lg:grid-cols-2">
        <form
          onSubmit={(e) => void onRegisterPasskey(e)}
          className="rounded-xl border border-border bg-surface p-5 space-y-3"
        >
          <h2 className="text-base font-semibold">WebAuthn Passkey HITL Enrollment</h2>
          <p className="text-xs text-muted">
            Register an Ed25519 authenticator key used to cryptographically verify single-use
            approval challenges at pipeline gates.
          </p>
          <input
            value={label}
            onChange={(e) => setLabel(e.target.value)}
            placeholder="Label (e.g. Primary YubiKey)"
            className="w-full rounded-md border border-border bg-canvas px-3 py-2 text-sm text-ink"
          />
          <input
            value={credId}
            onChange={(e) => setCredId(e.target.value)}
            required
            placeholder="Credential ID"
            className="w-full rounded-md border border-border bg-canvas px-3 py-2 text-sm text-ink"
          />
          <input
            value={pubHex}
            onChange={(e) => setPubHex(e.target.value)}
            required
            placeholder="Ed25519 Public Key (64-char hex)"
            className="w-full rounded-md border border-border bg-canvas px-3 py-2 text-xs font-mono text-ink"
          />
          <button
            type="submit"
            className="rounded-md bg-accent text-canvas px-4 py-2 text-xs font-semibold"
          >
            Register Passkey
          </button>
        </form>

        <div className="rounded-xl border border-border bg-surface p-5 space-y-3">
          <h2 className="text-base font-semibold">Registered Passkeys ({passkeys.length})</h2>
          {passkeys.length === 0 ? (
            <p className="text-xs text-muted">No WebAuthn passkeys registered yet.</p>
          ) : (
            <ul className="space-y-2 text-xs">
              {passkeys.map((k) => (
                <li key={k.id} className="rounded border border-border bg-canvas p-3">
                  <div className="flex justify-between gap-2 font-semibold">
                    <span>{k.label || k.credential_id}</span>
                    <span className="uppercase text-muted">{k.algorithm} · cnt={k.sign_count}</span>
                  </div>
                  <div className="text-muted mt-1 break-all">
                    ID: <code>{k.credential_id}</code> · Key: <code>{k.public_key_hex.slice(0, 20)}…</code>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>
      </section>

      <section className="space-y-3">
        <h2 className="text-base font-semibold">Embedded Regorus Policy Packs ({packs.length})</h2>
        <div className="grid gap-4 md:grid-cols-2">
          {packs.map((p) => (
            <div key={p.name} className="rounded-xl border border-border bg-surface p-4 space-y-2">
              <div className="flex items-center justify-between gap-2">
                <h3 className="font-semibold text-sm">{p.name}</h3>
                <span className="text-[11px] text-muted">v{p.version}</span>
              </div>
              <p className="text-[11px] text-muted">
                <code>{p.package}</code> · sha256: <code>{p.sha256.slice(0, 16)}…</code>
              </p>
              <pre className="rounded border border-border bg-canvas p-2 text-[11px] max-h-40 overflow-auto">
                {p.rego_source}
              </pre>
            </div>
          ))}
        </div>
      </section>

      <section className="space-y-3">
        <h2 className="text-base font-semibold">Immutable Hash-Chained Audit Ledger ({entries.length})</h2>
        <div className="rounded-xl border border-border bg-surface p-4 overflow-x-auto">
          {entries.length === 0 ? (
            <p className="text-sm text-muted">No events logged yet.</p>
          ) : (
            <table className="w-full text-xs">
              <thead>
                <tr className="border-b border-border text-muted text-left">
                  <th className="py-2 pr-3">Seq</th>
                  <th className="py-2 pr-3">Event</th>
                  <th className="py-2 pr-3">Actor</th>
                  <th className="py-2 pr-3">Entry Hash</th>
                  <th className="py-2">Time</th>
                </tr>
              </thead>
              <tbody>
                {entries.map((e) => (
                  <tr key={e.id} className="border-b border-border/50">
                    <td className="py-2 pr-3">{e.seq}</td>
                    <td className="py-2 pr-3"><code>{e.event_type}</code></td>
                    <td className="py-2 pr-3">{e.actor_id}</td>
                    <td className="py-2 pr-3"><code>{e.entry_hash.slice(0, 16)}…</code></td>
                    <td className="py-2 text-muted">{new Date(e.created_at).toLocaleString()}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </section>
    </div>
  );
}
