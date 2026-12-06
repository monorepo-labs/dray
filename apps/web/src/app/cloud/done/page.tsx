import type { Metadata } from "next";

import { SiteNav } from "@/components/home/SiteNav";

import { H1 } from "@/app/download/styles";

export const metadata: Metadata = {
  title: "Done - Dray",
  robots: { index: false },
};

/// Where a checkout opened from the app comes back to. The app reads the
/// result itself, so this only sends the reader back to it.
export default function CloudDone() {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <header className="px-5 pb-[120px] sm:px-8">
        <div className="mx-auto w-full max-w-[960px]">
          <SiteNav bare />
          <div className="lg:ml-[102px] lg:max-w-[756px]">
            <h1 className={H1}>Back to Dray</h1>
          </div>
        </div>
      </header>
    </div>
  );
}
