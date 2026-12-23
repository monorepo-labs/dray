/// <reference types="vite/client" />

/// The branch the dev server was started on, read once at config load in
/// `vite.config.ts` and folded to a constant by `define` — so the dev badge
/// that reads it costs a production bundle nothing. `null` outside a repository
/// and on a detached HEAD.
declare const __DEV_BRANCH__: string | null;

interface ImportMetaEnv {
  /// `1` puts the sign-in gate back in a dev build; see `gatesSignIn`.
  readonly VITE_DRAY_SIGN_IN?: string;
  /// A changelog.json to read in place of drayhq.com's, for trying the
  /// what's-new card and dialog against a hand-written feed in a dev build.
  readonly VITE_DRAY_CHANGELOG_URL?: string;
  /// Has a dev build act as if today were a holiday: `1`, or `moves` or `still`
  /// to force how the scene is drawn; see `holidayNow`.
  readonly VITE_DRAY_HOLIDAY?: string;
}
