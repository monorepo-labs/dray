import type { ReactNode } from "react";

import { SignInShell } from "@/components/account/SignInShell";

/// The site's sign-in page, set in Inter all through. Its own file because
/// `SignInShell` draws `SiteNav`, a server component `_parts` can't import.
export function SiteShell({ children }: { children: ReactNode }) {
  return (
    <SignInShell>
      <div className="font-inter">{children}</div>
    </SignInShell>
  );
}
