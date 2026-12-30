"use client";

import { useEffect, useState } from "react";
import { enterpriseApi } from "@/lib/api-enterprise";
import { extendedApi } from "@/lib/api-extended";

export default function RoadmapPage() {
  const [roadmaps, setRoadmaps] = useState<Array<{ id: string; name: string; year: number; description: string }>>([]);
  const [activeId, setActiveId] = useState<string>("");
  const [items, setItems] = useState<Array<{ id: string; title: string; quarter: string; status: string; epic_code: string; intent_stub: string }>>([]);
  const [rmName, setRmName] = useState("");
  const [itemTitle, setItemTitle] = useState("");
  const [quarter, setQuarter] = useState("Q1");
  const [bulkText, setBulkText] = useState("");
  const [error, setError] = useState<string | null>(null);

  async function loadRoadmaps() {
    try {
      const res = await enterpriseApi.listRoadmaps();
      setRoadmaps(res.roadmaps);
      if (!activeId && res.roadmaps[0]) setActiveId(res.roadmaps[0].id);
    } catch (e) { setError(e instanceof Error ? e.message : "Failed to load roadmaps"); }
  }

  useEffect(() => { void loadRoadmaps(); }, []);
  useEffect(() => {
    if (!activeId) return;
    void enterpriseApi.listRoadmapItems(activeId).then((r) => setItems(r.items)).catch(() => {});
  }, [activeId]);

  async function addRoadmap(e: React.FormEvent) {
    e.preventDefault();
    if (!rmName.trim()) return;
    await enterpriseApi.createRoadmap({ name: rmName.trim(), year: 2027 });
    setRmName("");
    await loadRoadmaps();
  }

  async function addItem(e: React.FormEvent) {
    e.preventDefault();
    if (!activeId || !itemTitle.trim()) return;
    await enterpriseApi.createRoadmapItem(activeId, { title: itemTitle.trim(), quarter, epic_code: "RM-EPIC", intent_stub: itemTitle.trim() });
    setItemTitle("");
    const res = await enterpriseApi.listRoadmapItems(activeId);
    setItems(res.items);
  }

  async function importBulk() {
    if (!activeId || !bulkText.trim()) return;
    await extendedApi.importRoadmapItems(activeId, bulkText);
    setBulkText("");
    const res = await enterpriseApi.listRoadmapItems(activeId);
    setItems(res.items);
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold">Product Roadmap</h1>
        <p className="text-sm text-muted">Multi-roadmap quarterly portfolio grid with pre-zero intent stubs ready to launch into Specter projects.</p>
      </div>
      {error && <div className="rounded border border-danger/40 bg-danger/10 p-3 text-xs text-danger">{error}</div>}
      <form onSubmit={addRoadmap} className="flex flex-wrap gap-2">
        <input value={rmName} onChange={(e) => setRmName(e.target.value)} placeholder="New roadmap name (e.g. 2027 Platform)" className="flex-1 min-w-56 rounded border border-border bg-elevated px-3 py-2 text-sm" />
        <button type="submit" className="rounded bg-accent px-4 py-2 text-sm font-semibold text-black">Create Roadmap</button>
      </form>
      <div className="flex flex-wrap gap-2">
        {roadmaps.map((r) => (
          <button key={r.id} type="button" onClick={() => setActiveId(r.id)} className={`rounded px-3 py-1.5 text-xs border ${activeId === r.id ? "bg-accent/15 border-accent text-accent" : "border-border bg-surface text-muted"}`}>
            {r.name} ({r.year})
          </button>
        ))}
      </div>
      {activeId && (
        <>
          <form onSubmit={addItem} className="flex flex-wrap gap-2">
            <input value={itemTitle} onChange={(e) => setItemTitle(e.target.value)} placeholder="Epic / initiative title" className="flex-1 min-w-56 rounded border border-border bg-elevated px-3 py-2 text-sm" />
            <select value={quarter} onChange={(e) => setQuarter(e.target.value)} className="rounded border border-border bg-elevated px-3 py-2 text-sm">
              <option value="Q1">Q1</option><option value="Q2">Q2</option><option value="Q3">Q3</option><option value="Q4">Q4</option>
            </select>
            <button type="submit" className="rounded border border-accent/50 bg-accent/15 px-4 py-2 text-sm text-accent">Add Item</button>
          </form>
          <div className="rounded-xl border border-border bg-surface p-3 flex flex-col sm:flex-row gap-2">
            <textarea value={bulkText} onChange={(e) => setBulkText(e.target.value)} rows={2} placeholder="Bulk CSV/MD import (e.g. Q2,Auth Hardening,EPIC-2 or - Q3 | Telemetry)" className="flex-1 rounded border border-border bg-elevated px-2 py-1.5 text-xs" />
            <button type="button" onClick={() => void importBulk()} className="rounded bg-accent px-3 py-1.5 text-xs font-semibold text-black h-fit">Import</button>
          </div>
          <div className="grid gap-3 sm:grid-cols-4">
            {["Q1", "Q2", "Q3", "Q4"].map((q) => (
              <div key={q} className="rounded-xl border border-border bg-surface p-4 space-y-2">
                <h2 className="font-semibold text-sm">{q}</h2>
                {items.filter((i) => i.quarter === q).map((i) => (
                  <div key={i.id} className="rounded border border-border bg-elevated p-2.5 text-xs">
                    <div className="font-medium">{i.title}</div>
                    <div className="text-muted">{i.status}</div>
                  </div>
                ))}
                {items.filter((i) => i.quarter === q).length === 0 && <div className="text-xs text-muted">Empty</div>}
              </div>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
