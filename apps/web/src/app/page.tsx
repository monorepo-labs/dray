import { Bots } from "@/components/home/Bots";
import { Closing } from "@/components/home/Closing";
import { Everywhere } from "@/components/home/Everywhere";
import { Faq } from "@/components/home/Faq";
import { Features } from "@/components/home/Features";
import { Hero } from "@/components/home/Hero";
import { Island } from "@/components/home/Island";
import { Proof } from "@/components/home/Proof";
import { Sandboxes } from "@/components/home/Sandboxes";
import { Subscriptions } from "@/components/home/Subscriptions";
import { Testimonials } from "@/components/home/Testimonials";
import { COMPANY, DOWNLOAD, REPO } from "@/lib/links";

// Hardcoded, not `siteUrl`: a preview deploy must still name the real site.
const SITE = "https://www.drayhq.com";

const SCHEMA = JSON.stringify({
  "@context": "https://schema.org",
  "@graph": [
    { "@type": "WebSite", "@id": `${SITE}/#website`, name: "Dray", url: SITE, publisher: { "@id": `${SITE}/#org` } },
    {
      "@type": "Organization",
      "@id": `${SITE}/#org`,
      name: COMPANY,
      url: SITE,
      logo: `${SITE}/icon.png`,
      sameAs: [REPO, "https://x.com/dray_hq"],
    },
    {
      "@type": "SoftwareApplication",
      name: "Dray",
      url: SITE,
      description: "A free, open-source agentic development environment (ADE) for every coding agent: Claude Code, Codex, Grok Build, pi, omp, fx, OpenCode, Antigravity and any ACP agent.",
      applicationCategory: "DeveloperApplication",
      operatingSystem: "macOS, Windows, Linux, iOS, Android",
      downloadUrl: DOWNLOAD,
      license: "https://www.apache.org/licenses/LICENSE-2.0",
      offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
      publisher: { "@id": `${SITE}/#org` },
    },
  ],
});

export default function Home() {
  return (
    <div
      data-home
      className="min-h-screen overflow-x-clip bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]"
    >
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: SCHEMA }} />
      <Hero />
      <main>
        <Bots />
        <Proof />
        <Everywhere />
        <Subscriptions />
        <Sandboxes />
        <Island />
        <Features />
        <Testimonials />
        <Faq />
      </main>
      <Closing />
    </div>
  );
}