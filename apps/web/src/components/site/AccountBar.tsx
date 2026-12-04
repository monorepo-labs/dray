import { NAV_CELL, SiteBar } from "@/components/home/SiteNav";

import { Avatar } from "./Avatar";

/// The site's bar on a signed-in page outside the web app: the wordmark, and
/// the reader's own address where the links would be.
export function AccountBar({ user }: { user: { name: string; email: string; image?: string | null } }) {
  return (
    <SiteBar bare>
      <a
        href="/app"
        className={`${NAV_CELL} flex px-4 normal-case!`}
      >
        <Avatar user={user} size={20} />
        {user.email}
      </a>
    </SiteBar>
  );
}
