// The account pages' pieces, on the site's design system (`site/ui.ts`):
// Inter labels, surface rows 2px apart, the site's three buttons.

import { CARD_TITLE, TITLE as TITLE_TYPE } from "@/components/site/ui";

export { DANGER, ERROR, INPUT, LABEL, PAGE, PRIMARY, SECONDARY } from "@/components/site/ui";

export const H1 = `pt-16 text-balance sm:pt-[100px] ${TITLE_TYPE}`;

export const LEAD = "mt-4 text-[15px] leading-6 text-site-muted";

export const MUTED = "text-site-muted";

export const BOX = "bg-site-surface";

/// A list of surface rows, 2px apart.
export const ROWS = "flex flex-col gap-0.5 [&>*]:bg-site-surface";

/// A page's own heading inside the web app: 48 tall, beside its one action.
export const TITLE = TITLE_TYPE;

export const SECTION_TITLE = CARD_TITLE;
