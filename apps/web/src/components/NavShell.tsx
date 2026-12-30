"use client";

import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import { useEffect, useState } from "react";

const NAV_ITEMS = [
  { href: "/", label: "Home & Projects", group: "Build" },
  { href: "/services", label: "Services & Cloud Blueprints", group: "Build" },
  { href: "/knowledge-graph", label: "Knowledge Graph", group: "Intelligence" },
  { href: "/workbench", label: "Workbench & Agents", group: "Intelligence" },
  { href: "/roadmap", label: "Product Roadmap", group: "Plan" },
  { href: "/insights", label: "Insights & Toolchain", group: "Observe" },
  { href: "/integrations", label: "Integrations & IDEs", group: "Connect" },
  { href: "/governance", label: "Governance & Ledger", group: "Secure" },
  { href: "/admin", label: "Admin, KB & Templates", group: "Admin" },
];

export function NavShell({ children }: { children: React.ReactNode }) {
  const pathname = usePathname();
  const router = useRouter();
  const [searchOpen, setSearchOpen] = useState(false);
  const [query, setQuery] = useState("");

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setSearchOpen((v) => !v);
      } else if (e.key === "Escape") {
        setSearchOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const filtered = NAV_ITEMS.filter(
    (item) =>
      item.label.toLowerCase().includes(query.trim().toLowerCase()) ||
      item.group.toLowerCase().includes(query.trim().toLowerCase()),
  );

  return (
    <div className="min-h-screen flex bg-canvas text-ink">
      <aside
        aria-label="Workspace navigation"
        className="hidden md:flex md:w-64 shrink-0 flex-col border-r border-border bg-surface/95"
      >
        <div className="h-14 px-4 flex items-center gap-2 border-b border-border">
          <span className="inline-flex h-7 w-7 items-center justify-center rounded-md bg-accent/15 border border-accent/40 text-accent text-xs font-bold">
            S
          </span>
          <div className="leading-tight">
            <div className="font-semibold tracking-tight text-sm">Specter</div>
            <div className="text-[11px] text-muted">Enterprise AI Factory</div>
          </div>
        </div>
        <div className="p-3">
          <button
            type="button"
            onClick={() => setSearchOpen(true)}
            className="w-full flex items-center justify-between rounded-md border border-border bg-elevated px-3 py-1.5 text-xs text-muted hover:text-ink transition-colors"
          >
            <span>Jump to page...</span>
            <kbd className="rounded border border-border px-1 py-0.5 text-[10px]">Ctrl+K</kbd>
          </button>
        </div>
        <nav aria-label="Primary" className="flex-1 overflow-y-auto px-2 pb-4 space-y-1">
          {NAV_ITEMS.map((item) => {
            const active = item.href === "/" ? pathname === "/" : pathname.startsWith(item.href);
            return (
              <Link
                key={item.href}
                href={item.href}
                className={`block rounded-md px-3 py-2 text-sm transition-colors ${
                  active
                    ? "bg-accent/15 text-accent border border-accent/30 font-medium"
                    : "text-muted hover:text-ink hover:bg-elevated border border-transparent"
                }`}
              >
                <span className="block">{item.label}</span>
                <span className="block text-[10px] opacity-70">{item.group}</span>
              </Link>
            );
          })}
        </nav>
        <div className="border-t border-border p-3 text-[11px] text-muted">
          PG17 RLS · Regorus OPA · SpecterVeil · rmcp 3.17
        </div>
      </aside>

      <div className="flex-1 min-w-0 flex flex-col">
        <header className="md:hidden sticky top-0 z-20 border-b border-border bg-surface/95 backdrop-blur px-4 h-12 flex items-center justify-between">
          <Link href="/" className="font-semibold text-sm text-ink">
            Specter
          </Link>
          <button
            type="button"
            onClick={() => setSearchOpen(true)}
            className="rounded border border-border px-2.5 py-1 text-xs text-muted"
          >
            Menu / Ctrl+K
          </button>
        </header>
        <main className="flex-1 mx-auto w-full max-w-7xl px-4 sm:px-6 py-6">{children}</main>
        <footer className="border-t border-border py-3 px-6 text-center text-xs text-muted">
          Specter Enterprise AI-SDLC · 8D SpecterScore™ · NIST CSF 2.0 &amp; IR 8547 · Ed25519 DSSE
        </footer>
      </div>

      {searchOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="Quick navigation"
          className="fixed inset-0 z-50 flex items-start justify-center bg-black/60 p-4 pt-20"
          onClick={() => setSearchOpen(false)}
        >
          <div
            className="w-full max-w-md rounded-xl border border-border bg-surface shadow-2xl overflow-hidden"
            onClick={(e) => e.stopPropagation()}
          >
            <input
              autoFocus
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search routes (services, graph, workbench, roadmap, admin)..."
              className="w-full border-b border-border bg-elevated px-4 py-3 text-sm text-ink placeholder:text-muted outline-none"
            />
            <ul className="max-h-72 overflow-y-auto p-2 space-y-1">
              {filtered.map((item) => (
                <li key={item.href}>
                  <button
                    type="button"
                    onClick={() => {
                      setSearchOpen(false);
                      setQuery("");
                      router.push(item.href);
                    }}
                    className="w-full text-left rounded-md px-3 py-2 text-sm hover:bg-elevated flex justify-between"
                  >
                    <span>{item.label}</span>
                    <span className="text-xs text-muted">{item.group}</span>
                  </button>
                </li>
              ))}
              {filtered.length === 0 && (
                <li className="px-3 py-4 text-center text-xs text-muted">No matching routes.</li>
              )}
            </ul>
          </div>
        </div>
      )}
    </div>
  );
}
