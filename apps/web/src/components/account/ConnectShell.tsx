import type { ReactNode } from "react";

import { SignInShell } from "./SignInShell";

/// The page around an assistant's sign-in: the site's sign-in page, set in
/// Inter all through.
export function ConnectShell({ children }: { children: ReactNode }) {
  return (
    <SignInShell>
      <div className="font-inter">{children}</div>
    </SignInShell>
  );
}
