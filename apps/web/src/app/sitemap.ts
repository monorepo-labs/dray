import type { MetadataRoute } from "next";
import { SITE } from "@/lib/links";
import { COMPETITORS } from "@/lib/vs";

/// The site's public pages. The docs are another deployment behind a rewrite
/// and list their own.
export default function sitemap(): MetadataRoute.Sitemap {
  const pages = ["", "/download", "/plugins", "/faq", "/help", "/changelog", "/support", "/vs"];
  // A comparison changes when its facts are checked again, so that date is its lastmod.
  return [
    ...pages.map((path) => ({ url: `${SITE}${path}` })),
    ...COMPETITORS.map((c) => ({ url: `${SITE}/vs/${c.slug}`, lastModified: c.checked_on })),
  ];
}
