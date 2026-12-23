import type { Metadata } from "next";

import { Closing } from "@/components/home/Closing";
import { SiteNav } from "@/components/home/SiteNav";
import { loadPlugins, PLUGINS_REGISTRY } from "@/lib/plugins";

import { H1, LEDE, LINK } from "../download/styles";
import { PluginCard } from "./cards";

export const metadata: Metadata = {
  title: "Plugins - Dray",
  description: "Plugins people have built for Dray, like sandbox providers and issue trackers. Install one with one command.",
};

// The listing changes on its own repo's merges, not this site's deploys.
export const revalidate = 600;

export default async function Plugins() {
  const plugins = await loadPlugins();
  return (
    <div
      data-home
      className="min-h-screen overflow-x-clip bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]"
    >
      <header className="px-5 pb-[120px] sm:px-8 light:bg-[#F4F4F2]">
        <div className="mx-auto w-full max-w-[960px]">
          <SiteNav bare current="plugins" />
          <div className="lg:ml-[102px] lg:max-w-[756px]">
            <h1 className={H1}>Plugins</h1>
            <p className={`mt-4 leading-6 tracking-[-0.01em] ${LEDE}`}>
              Install one from Settings, Sandboxes for a sandbox and Integrations for an issue tracker, or copy its command.
            </p>
          </div>
          <div className="mt-16 grid gap-[2px] sm:grid-cols-2 lg:grid-cols-3">
            {plugins.map((p) => (
              <PluginCard key={p.name} plugin={p} />
            ))}
          </div>
          {plugins.length === 0 && (
            <p className={`text-[15px] leading-[22px] ${LEDE}`}>
              The listing couldn&apos;t be read just now. It lives at{" "}
              <a href={PLUGINS_REGISTRY} className={LINK}>
                monorepo-labs/dray-plugins
              </a>
              .
            </p>
          )}
          <div className="mt-16 grid gap-6 sm:grid-cols-2 lg:ml-[102px] lg:max-w-[756px]">
            <section className="flex flex-col gap-1">
              <h2 className="text-[20px] leading-[26px] tracking-[-0.02em]">List yours</h2>
              <p className="text-[15px] leading-[22px] text-[#8A8A8A] light:text-[#6B6B6B]">
                Make one and open a pull request on dray-plugins.{" "}
                <a href="/docs/plugins/list-your-plugin" className={LINK}>
                  How to list it
                </a>
              </p>
            </section>
            <section className="flex flex-col gap-1">
              <h2 className="text-[20px] leading-[26px] tracking-[-0.02em]">Before you install</h2>
              <p className="text-[15px] leading-[22px] text-[#8A8A8A] light:text-[#6B6B6B]">
                A plugin runs code on your machine. Dray shows who made it and asks first.
              </p>
            </section>
          </div>
        </div>
      </header>
      <Closing />
    </div>
  );
}
