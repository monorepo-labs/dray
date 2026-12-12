// The site's design system, as Paper's "Website · Design system" frame draws
// it: one type scale, three buttons, one card surface. Inter throughout; mono
// is for code alone. Every size and gap is on the 4px grid.

export const DISPLAY = "text-[46px] leading-[54px] font-light tracking-[-0.03em]";
export const TITLE = "text-[28px] leading-8 font-light tracking-[-0.03em] sm:text-4xl sm:leading-10";
export const CARD_TITLE = "text-xl leading-7 tracking-[-0.02em]";
export const BODY_LARGE = "text-[17px] leading-6 tracking-[-0.01em]";
export const BODY = "text-[15px] leading-6";
export const SMALL = "text-sm leading-5";
export const LABEL = "text-[13px] leading-4 font-medium text-site-label";

/// Every page's ground: the site's black (white in light), Inter.
export const PAGE = "min-h-screen overflow-x-clip bg-site-page font-inter text-site-text antialiased";

/// A card or row: 10% white on the page, set 2px apart from its neighbours.
export const SURFACE = "bg-site-surface";

const BUTTON =
  "inline-flex h-10 shrink-0 cursor-pointer items-center justify-center gap-2 rounded-md px-4 text-sm leading-5 font-medium transition disabled:cursor-not-allowed disabled:opacity-50";

/// White, with the inset foot. Near-black in light, but white on a blue card,
/// which is always dark.
export const PRIMARY = `${BUTTON} bg-white text-[#0B0B0F] shadow-[inset_0_-1px_0_#4D4C4C,0_1px_2px_#00000040] hover:opacity-90 light:bg-[#0A0A0A] light:text-white light:shadow-[0_1px_2px_#00000040]`;

/// A 20% line, no fill.
export const SECONDARY = `${BUTTON} border border-site-line text-site-text hover:bg-site-surface`;

/// The secondary button for what can't be undone.
export const DANGER = `${BUTTON} border border-[#FF5C5C66] text-[#FF7A7A] hover:bg-[#FF5C5C1A] light:text-[#D93636]`;

/// Text with a 30% underline.
export const LINK =
  "inline-flex h-10 items-center text-sm leading-5 font-medium text-site-text underline decoration-current/30 decoration-1 underline-offset-4 transition hover:decoration-current";

export const INPUT =
  "h-10 w-full min-w-0 rounded-md border border-site-line bg-site-page px-3 text-sm leading-5 text-site-text outline-none placeholder:text-site-muted focus:border-site-muted disabled:opacity-60";

export const ERROR = "text-sm leading-5 text-[#FF7A7A] light:text-[#D93636]";
