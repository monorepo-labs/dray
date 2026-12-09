import type { Highlight } from "@/lib/changelog";

/// The next release's highlights, as CHANGELOG.md will carry them. Pictures
/// are drawn in code ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx))
/// and captured at 2560×1440, white for What's New's white cards; for the
/// release itself they move to apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [];
