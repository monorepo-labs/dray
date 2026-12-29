import { MEDIUM, type Size as First } from "../_feed5/sizes";

/// Buttons are no longer the app's normal 32px one, so they need sizes too.
export type Size = First & { button: string; icon: string };

/// The pick to try as a whole timeline: Medium's text, corners and gaps, with
/// buttons at 34 and rows and the reply at 36. Its mic and Send are 28px, 4px
/// from the edge, so their sm corners sit inside its lg ones.
export const EVEN: Size = {
  ...MEDIUM,
  name: "Even",
  heights: "Buttons, Like and Reply 34 · rows and reply 36",
  row: "px-3.5 py-[7px]",
  button: "h-8.5 px-3",
  icon: "size-8.5",
  wide: "h-8.5 pr-3 pl-[9px]",
  folded: "h-9 pr-[9px]",
  box: "h-9 rounded-lg pl-3.5 pr-[3px] [&_button]:size-7 [&_button]:rounded-sm",
};
