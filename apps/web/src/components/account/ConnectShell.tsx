import { SiteNav } from "@/components/home/SiteNav";

import { H1, LEAD, PAGE } from "./styles";

/// The page around an assistant's sign-in.
export function ConnectShell({ children }: { children: React.ReactNode }) {
  return (
    <div data-home className={PAGE}>
      <main className="px-5 pb-[120px] sm:px-8">
        <div className="mx-auto w-full max-w-[960px]">
          <SiteNav bare />
          <div className="lg:ml-[102px] lg:max-w-[756px]">{children}</div>
        </div>
      </main>
    </div>
  );
}

/// What a sign-in that is over, or was never real, says.
export function ConnectExpired() {
  return (
    <>
      <h1 className={H1}>This sign-in has expired.</h1>
      <p className={LEAD}>Start again from your assistant.</p>
    </>
  );
}
