import { SiteBar } from "@/components/home/SiteNav";

import { Avatar } from "./Avatar";

/// The site's bar on a signed-in page outside the web app: the wordmark, and
/// the reader's own address where the links would be.
export function AccountBar({ user }: { user: { name: string; email: string; image?: string | null } }) {
  return (
    <SiteBar bare>
      <a
        href="/app"
        className="flex h-full items-center gap-2 border-l border-site-line px-4 text-[13px] leading-4 font-medium transition-colors hover:bg-site-surface"
      >
        <Avatar user={user} size={20} />
        {user.email}
      </a>
    </SiteBar>
  );
}
