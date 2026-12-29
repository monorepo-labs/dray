/// Three ways to size a post, each part at the size its job wants, in 4px steps.
///
/// What the app does today, which the steps sit around: its normal button is 32
/// with 14px text and 10px corners; the question card's rows are 37 and its box
/// 40, 8 apart; the permission card's command is 38; a settings row is 48; the
/// composer at one line is 56 with 18px corners.
///
/// The same in all three: buttons are the app's normal one, untouched. Rows share
/// its corners, the reply box has the composer's. The words are 16px, everything
/// under them 14px, and a row's text, the reply's and a lone Skip start on one line.
export type Size = {
  name: string;
  heights: string;
  /// A question's option or the command: 20px of text, the padding, 1px of border.
  row: string;
  rows: string;
  /// Between the words, the rows, the buttons and the reply.
  parts: string;
  skip: string;
  wide: string;
  folded: string;
  box: string;
};

export const SNUG: Size = {
  name: "Snug",
  heights: "Buttons 32 · rows 36 · Like and Reply 36 · reply 48",
  row: "px-3 py-[7px]",
  rows: "gap-1",
  parts: "gap-2",
  skip: "px-3",
  wide: "h-9",
  folded: "h-12 min-w-12",
  box: "h-12 pl-3 pr-[9px]",
};

export const MEDIUM: Size = {
  name: "Medium",
  heights: "Buttons 32 · rows 40 · Like and Reply 40 · reply 52",
  row: "px-3.5 py-[9px]",
  rows: "gap-1.5",
  parts: "gap-2.5",
  skip: "px-3.5",
  wide: "h-10",
  folded: "h-13 min-w-13",
  box: "h-13 pl-3.5 pr-[11px]",
};

export const ROOMY: Size = {
  name: "Roomy",
  heights: "Buttons 32 · rows 44 · Like and Reply 44 · reply 56",
  row: "px-4 py-[11px]",
  rows: "gap-2",
  parts: "gap-3",
  skip: "px-4",
  wide: "h-11",
  folded: "h-14 min-w-14",
  box: "h-14 pl-4 pr-[13px]",
};
