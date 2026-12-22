import type { MetadataRoute } from "next";
import { SITE } from "@/lib/links";

/// Crawl everything public; the signed-in pages and the API hold nothing to index.
export default function robots(): MetadataRoute.Robots {
  return {
    rules: { userAgent: "*", allow: "/", disallow: ["/api/", "/app/", "/connect/", "/link", "/login"] },
    sitemap: `${SITE}/sitemap.xml`,
  };
}
