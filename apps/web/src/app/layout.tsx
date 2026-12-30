import type { Metadata } from "next";
import { NavShell } from "@/components/NavShell";
import "./globals.css";

export const metadata: Metadata = {
  title: "Specter — Enterprise Spec-First AI Software Factory",
  description:
    "Governed AI-SDLC control plane with Postgres 17 FORCE RLS, SpecterVeil, Regorus OPA v1, Knowledge Graph, SpecterScore 8D + PQC, Cloud Blueprints, and multi-agent MCP.",
  openGraph: {
    title: "Specter — Enterprise Spec-First AI Software Factory",
    description:
      "Spec-first, policy-gated, and cryptographically attested software delivery across multi-agent IDEs.",
    type: "website",
  },
  twitter: {
    card: "summary_large_image",
    title: "Specter — Enterprise AI Software Factory",
    description:
      "Postgres 17 FORCE RLS, SpecterVeil, Regorus OPA v1, Ed25519 DSSE, and 23 MCP tools.",
  },
};

const JSON_LD = {
  "@context": "https://schema.org",
  "@type": "SoftwareApplication",
  name: "Specter",
  applicationCategory: "DeveloperApplication",
  operatingSystem: "Cross-platform",
  description:
    "Enterprise spec-first AI software factory with Postgres 17 FORCE RLS, SpecterVeil, Regorus OPA v1 policies, Ed25519 DSSE provenance, and MCP Apps.",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en">
      <head>
        <script type="application/ld+json">{JSON.stringify(JSON_LD)}</script>
      </head>
      <body className="antialiased">
        <NavShell>{children}</NavShell>
      </body>
    </html>
  );
}
