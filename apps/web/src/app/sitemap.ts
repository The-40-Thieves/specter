import type { MetadataRoute } from "next";

export default function sitemap(): MetadataRoute.Sitemap {
  const base = process.env.NEXT_PUBLIC_SITE_URL ?? "https://specter.local";
  const routes = [
    "",
    "/services",
    "/knowledge-graph",
    "/workbench",
    "/roadmap",
    "/insights",
    "/integrations",
    "/governance",
    "/admin",
  ];
  return routes.map((r) => ({
    url: `${base}${r}`,
    lastModified: new Date(),
    changeFrequency: "weekly",
    priority: r === "" ? 1 : 0.8,
  }));
}
