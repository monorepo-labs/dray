import type { MetadataRoute } from "next";
import { SITE } from "@/lib/links";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

/// Crawl everything public; the signed-in pages and the API hold nothing to index.
export default function robots(): MetadataRoute.Robots {
  return {
    rules: { userAgent: "*", allow: "/", disallow: ["/api/", "/app/", ...(MCP_ORIGIN ? ["/connect/"] : []), "/link", "/login"] },
    sitemap: `${SITE}/sitemap.xml`,
  };
}
