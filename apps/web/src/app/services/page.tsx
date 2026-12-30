"use client";

import { useEffect, useState } from "react";
import { enterpriseApi, type InfraBlueprintSession, type ServiceItem } from "@/lib/api-enterprise";
import { extendedApi } from "@/lib/api-extended";

export default function ServicesPage() {
  const [services, setServices] = useState<ServiceItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [slug, setSlug] = useState("");
  const [name, setName] = useState("");
  const [provider, setProvider] = useState("gcp");
  const [session, setSession] = useState<InfraBlueprintSession | null>(null);
  const [pipelines, setPipelines] = useState<Array<{ id: string; name: string; last_status: string }>>([]);

  async function load() {
    setLoading(true);
    setError(null);
    try {
      const res = await enterpriseApi.listServices();
      setServices(res.services);
    } catch (e) {
      setError(e instanceof Error ? e.message : "Failed to load services");
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void load();
  }, []);

  async function addService(e: React.FormEvent) {
    e.preventDefault();
    try {
      await enterpriseApi.createService({ slug, name, cloud_provider: provider });
      setSlug("");
      setName("");
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create service");
    }
  }

  async function generateInfraBlueprint(id: string) {
    try {
      const [res, pl] = await Promise.all([
        enterpriseApi.runInfraBlueprint(id, { cpu: 2, memory_gb: 2 }),
        extendedApi.listShippingPipelines(id).catch(() => ({ pipelines: [] })),
      ]);
      setSession(res.session);
      setPipelines(pl.pipelines);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Cloud Blueprint generation failed");
    }
  }

  async function addShippingPipeline(serviceId: string) {
    await extendedApi.createShippingPipeline(serviceId, "Production Rollout");
    const pl = await extendedApi.listShippingPipelines(serviceId);
    setPipelines(pl.pipelines);
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold">Services Hub &amp; Cloud Blueprint</h1>
        <p className="text-sm text-muted">Long-lived service catalog, Terraform IaC generator, and multi-cloud cost comparison (GCP vs AWS vs Azure vs OCI).</p>
      </div>
      {error && <div className="rounded-lg border border-danger/40 bg-danger/10 p-3 text-xs text-danger">{error}</div>}
      <div className="grid gap-6 lg:grid-cols-3">
        <div className="lg:col-span-2 rounded-xl border border-border bg-surface p-5 space-y-3">
          <h2 className="font-semibold">Registered Services</h2>
          {loading ? (
            <div className="h-24 animate-pulse rounded bg-elevated" />
          ) : services.length === 0 ? (
            <div className="rounded-lg border border-dashed border-border p-6 text-center text-sm text-muted">No services yet. Register your first service.</div>
          ) : (
            <div className="space-y-2">
              {services.map((s) => (
                <div key={s.id} className="rounded-lg border border-border bg-elevated p-4 flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <div className="font-medium text-sm">{s.name}</div>
                    <div className="text-xs text-muted">{s.slug} · {s.cloud_provider.toUpperCase()} · ${s.monthly_cost_usd.toFixed(2)}/mo</div>
                  </div>
                  <button
                    type="button"
                    onClick={() => void generateInfraBlueprint(s.id)}
                    className="rounded-md bg-accent px-3 py-1.5 text-xs font-semibold text-black"
                  >
                    Generate Cloud Blueprint
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
        <form onSubmit={addService} className="rounded-xl border border-border bg-surface p-5 space-y-3 h-fit">
          <h2 className="font-semibold">Register Service</h2>
          <input required placeholder="Service name" value={name} onChange={(e) => setName(e.target.value)} className="w-full rounded border border-border bg-elevated px-3 py-2 text-sm" />
          <input required placeholder="slug-name" value={slug} onChange={(e) => setSlug(e.target.value)} className="w-full rounded border border-border bg-elevated px-3 py-2 text-sm" />
          <select value={provider} onChange={(e) => setProvider(e.target.value)} className="w-full rounded border border-border bg-elevated px-3 py-2 text-sm">
            <option value="gcp">GCP Cloud Run</option>
            <option value="oci">OCI Container Instances</option>
            <option value="aws">AWS Fargate</option>
            <option value="azure">Azure Container Apps</option>
          </select>
          <button type="submit" className="w-full rounded bg-accent py-2 text-sm font-semibold text-black">Add Service</button>
        </form>
      </div>

      {session && (
        <section className="rounded-xl border border-accent/30 bg-surface p-5 space-y-4">
          <h2 className="font-semibold">Cloud Blueprint Output — {session.cloud_provider.toUpperCase()}</h2>
          <div className="grid gap-3 sm:grid-cols-4">
            {Object.entries(session.cost_comparison_json)
              .filter(([k]) => k !== "recommended")
              .map(([k, v]) => (
                <div key={k} className="rounded-lg border border-border bg-elevated p-3">
                  <div className="text-[11px] text-muted">{k.replace(/_/g, " ")}</div>
                  <div className="text-lg font-bold">${String(v)}/mo</div>
                </div>
              ))}
          </div>
          <pre className="overflow-x-auto rounded-lg border border-border bg-elevated p-4 text-xs">{session.terraform_hcl}</pre>
          <div className="pt-2 border-t border-border flex flex-wrap items-center justify-between gap-2">
            <span className="text-xs font-semibold">Shipping Pipelines ({pipelines.length})</span>
            <button type="button" onClick={() => void addShippingPipeline(session.service_id)} className="rounded border border-ok/40 bg-ok/15 px-3 py-1 text-xs text-ok">
              Add Shipping Pipeline
            </button>
          </div>
          {pipelines.length > 0 && (
            <ul className="space-y-1 text-xs">
              {pipelines.map((pl) => <li key={pl.id} className="rounded border border-border bg-elevated px-3 py-1.5">{pl.name} · <span className="text-ok">{pl.last_status}</span></li>)}
            </ul>
          )}
        </section>
      )}
    </div>
  );
}
