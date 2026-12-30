"use client";

import { useEffect, useState } from "react";
import { enterpriseApi } from "@/lib/api-enterprise";
import { extendedApi } from "@/lib/api-extended";

export function AdminGovernancePanels() {
  const [kbDocs, setKbDocs] = useState<Array<{ id: string; title: string; priority: string; stage_scope: string; folder: string }>>([]);
  const [stages, setStages] = useState<Array<{ id: string; slug: string; name: string; position_after: string; requires_approval: boolean }>>([]);
  const [policies, setPolicies] = useState<Array<{ id: string; name: string; category: string; framework: string; stage_scope: string; enabled: boolean }>>([]);
  const [teams, setTeams] = useState<Array<{ id: string; slug: string; name: string; description: string }>>([]);
  const [tier, setTier] = useState("standard");
  const [flags, setFlags] = useState<Record<string, boolean>>({});

  const [kbTitle, setKbTitle] = useState("");
  const [kbBody, setKbBody] = useState("");
  const [stageSlug, setStageSlug] = useState("");
  const [stageName, setStageName] = useState("");
  const [stageAfter, setStageAfter] = useState("architecture");
  const [stageCheck, setStageCheck] = useState<string | null>(null);
  const [polName, setPolName] = useState("");
  const [teamName, setTeamName] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  async function refresh() {
    const [k, s, p, t, cfg] = await Promise.all([
      enterpriseApi.listKb().catch(() => ({ documents: [] })),
      enterpriseApi.listCustomStages().catch(() => ({ stages: [] })),
      extendedApi.listCustomPolicies().catch(() => ({ policies: [] })),
      enterpriseApi.listTeams().catch(() => ({ teams: [] })),
      enterpriseApi.getTenantSettings().catch(() => ({ settings: { default_model_tier: "standard", allow_unapproved_access: false, feature_flags_json: {} } })),
    ]);
    setKbDocs(k.documents);
    setStages(s.stages);
    setPolicies(p.policies);
    setTeams(t.teams);
    setTier(cfg.settings.default_model_tier);
    setFlags(cfg.settings.feature_flags_json ?? {});
  }

  useEffect(() => {
    void refresh();
  }, []);

  async function addKb(e: React.FormEvent) {
    e.preventDefault();
    if (!kbTitle.trim()) return;
    const res = await enterpriseApi.createKb({ title: kbTitle.trim(), content_md: kbBody.trim() || "Standard policy guidance." });
    setKbTitle(""); setKbBody("");
    setNotice(`Saved KB doc (SpecterVeil action: ${res.veil_action ?? "pass"})`);
    await refresh();
  }

  async function checkAndSaveStage(e: React.FormEvent) {
    e.preventDefault();
    const v = await extendedApi.validateCustomStage({ slug: stageSlug.trim(), position_after: stageAfter });
    if (!v.valid) {
      setStageCheck(`Invalid: ${v.errors.join("; ")}`);
      return;
    }
    await enterpriseApi.createCustomStage({ slug: stageSlug.trim(), name: stageName.trim(), position_after: stageAfter, requires_approval: true });
    setStageSlug(""); setStageName("");
    setStageCheck("Validated & saved.");
    await refresh();
  }

  async function addPolicy(e: React.FormEvent) {
    e.preventDefault();
    if (!polName.trim()) return;
    await extendedApi.createCustomPolicy({ name: polName.trim(), category: "security", framework: "OWASP", stage_scope: "all", rule_description: polName.trim() });
    setPolName("");
    await refresh();
  }

  async function addTeam(e: React.FormEvent) {
    e.preventDefault();
    if (!teamName.trim()) return;
    const slug = teamName.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
    await enterpriseApi.createTeam({ slug, name: teamName.trim() });
    setTeamName("");
    await refresh();
  }

  async function saveSettings() {
    await enterpriseApi.updateTenantSettings({ default_model_tier: tier, allow_unapproved_access: false, feature_flags_json: flags });
    setNotice("Tenant model tier & feature flags saved.");
  }

  return (
    <div className="space-y-6">
      {notice && <div className="rounded border border-ok/40 bg-ok/10 px-3 py-2 text-xs text-ok">{notice}</div>}

      <div className="grid gap-6 lg:grid-cols-2">
        <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
          <h2 className="font-semibold text-sm">Company Context KB ({kbDocs.length})</h2>
          <form onSubmit={addKb} className="space-y-2">
            <input value={kbTitle} onChange={(e) => setKbTitle(e.target.value)} placeholder="KB document title" className="w-full rounded border border-border bg-elevated px-2.5 py-1.5 text-xs" />
            <textarea value={kbBody} onChange={(e) => setKbBody(e.target.value)} rows={2} placeholder="Markdown guidelines (auto-scanned by SpecterVeil)" className="w-full rounded border border-border bg-elevated px-2.5 py-1.5 text-xs" />
            <button type="submit" className="rounded bg-accent px-3 py-1.5 text-xs font-semibold text-black">Add KB Document</button>
          </form>
          <ul className="space-y-1 text-xs">{kbDocs.map((d) => <li key={d.id} className="rounded border border-border bg-elevated px-2.5 py-1.5">{d.title} <span className="text-muted">({d.priority}/{d.stage_scope})</span></li>)}</ul>
        </section>

        <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
          <h2 className="font-semibold text-sm">Custom Stage Builder ({stages.length})</h2>
          <form onSubmit={checkAndSaveStage} className="space-y-2">
            <div className="flex gap-2">
              <input value={stageSlug} onChange={(e) => setStageSlug(e.target.value)} placeholder="slug-name" className="flex-1 rounded border border-border bg-elevated px-2.5 py-1.5 text-xs" />
              <input value={stageName} onChange={(e) => setStageName(e.target.value)} placeholder="Display Name" className="flex-1 rounded border border-border bg-elevated px-2.5 py-1.5 text-xs" />
            </div>
            <div className="flex gap-2">
              <select value={stageAfter} onChange={(e) => setStageAfter(e.target.value)} className="flex-1 rounded border border-border bg-elevated px-2.5 py-1.5 text-xs">
                <option value="intent">after intent</option>
                <option value="prd_spec">after prd_spec</option>
                <option value="architecture">after architecture</option>
                <option value="user_stories">after user_stories</option>
              </select>
              <button type="submit" className="rounded bg-accent px-3 py-1.5 text-xs font-semibold text-black">Validate &amp; Save</button>
            </div>
            {stageCheck && <div className="text-[11px] text-accent">{stageCheck}</div>}
          </form>
          <ul className="space-y-1 text-xs">{stages.map((s) => <li key={s.id} className="rounded border border-border bg-elevated px-2.5 py-1.5">{s.name} (<code>{s.slug}</code> after {s.position_after})</li>)}</ul>
        </section>
      </div>

      <div className="grid gap-6 lg:grid-cols-3">
        <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
          <h2 className="font-semibold text-sm">Custom Policies ({policies.length})</h2>
          <form onSubmit={addPolicy} className="flex gap-2">
            <input value={polName} onChange={(e) => setPolName(e.target.value)} placeholder="Policy rule name" className="flex-1 rounded border border-border bg-elevated px-2 py-1.5 text-xs" />
            <button type="submit" className="rounded bg-accent px-3 py-1.5 text-xs font-semibold text-black">Add</button>
          </form>
          <ul className="space-y-1 text-xs">{policies.map((p) => <li key={p.id} className="rounded border border-border bg-elevated px-2 py-1">{p.name}</li>)}</ul>
        </section>

        <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
          <h2 className="font-semibold text-sm">Teams ({teams.length})</h2>
          <form onSubmit={addTeam} className="flex gap-2">
            <input value={teamName} onChange={(e) => setTeamName(e.target.value)} placeholder="Team name" className="flex-1 rounded border border-border bg-elevated px-2 py-1.5 text-xs" />
            <button type="submit" className="rounded bg-accent px-3 py-1.5 text-xs font-semibold text-black">Add</button>
          </form>
          <ul className="space-y-1 text-xs">{teams.map((t) => <li key={t.id} className="rounded border border-border bg-elevated px-2 py-1">{t.name}</li>)}</ul>
        </section>

        <section className="rounded-xl border border-border bg-surface p-5 space-y-3">
          <h2 className="font-semibold text-sm">Tenant Model Tier &amp; Flags</h2>
          <select value={tier} onChange={(e) => setTier(e.target.value)} className="w-full rounded border border-border bg-elevated px-2 py-1.5 text-xs">
            <option value="premium">premium</option>
            <option value="standard">standard</option>
            <option value="fast">fast</option>
          </select>
          <div className="grid grid-cols-2 gap-1 text-[11px]">
            {Object.entries(flags).map(([k, v]) => (
              <label key={k} className="flex items-center gap-1.5">
                <input type="checkbox" checked={v} onChange={(e) => setFlags({ ...flags, [k]: e.target.checked })} />
                <span>{k.replace(/_/g, " ")}</span>
              </label>
            ))}
          </div>
          <button type="button" onClick={() => void saveSettings()} className="w-full rounded bg-accent py-1.5 text-xs font-semibold text-black">Save Settings</button>
        </section>
      </div>
    </div>
  );
}
