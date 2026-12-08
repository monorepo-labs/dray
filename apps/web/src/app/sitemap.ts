import type { MetadataRoute } from "next";
import { COMPETITORS } from "@/lib/vs";

// Hardcoded, not `siteUrl`: a preview deploy must still name the real site.
const SITE = "https://www.drayhq.com";

/// The site's public pages. The docs are another deployment behind a rewrite
/// and list their own.
export default function sitemap(): MetadataRoute.Sitemap {
  const pages = ["", "/download", "/faq", "/help", "/changelog", "/support", "/vs", ...COMPETITORS.map((c) => `/vs/${c.slug}`)];
  return pages.map((path) => ({ url: `${SITE}${path}` }));
}
