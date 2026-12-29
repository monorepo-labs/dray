import type { PermissionOption } from "@/types/events";

import { CSV, LAUNCH, MIGRATE, NUMBERS, PORTAL, PRICING, REMINDERS, SIGNIN } from "../_feed2/data";
import Board from "../_feed6/board";

export const frame = { id: "Vn4Kd", title: "A4 Kinds of post", width: 1928, of: "frame:feed/kinds" };

const LONG = {
  ...MIGRATE,
  id: "compare",
  task: "Export invoices as CSV",
  age: "5m",
  permission: {
    description: "Check December's export against November's",
    command: "node scripts/compare-exports.mjs --from 2026-11 --to 2026-12",
    options: [
      { id: "once", label: "Allow once", kind: "once", behavior: "allow" },
      { id: "rule", label: "Always allow node scripts/compare-exports.mjs --from 2026-11 --to:*", kind: "always_rule", behavior: "allow" },
      { id: "deny", label: "Deny", kind: "deny", behavior: "deny" },
    ] satisfies PermissionOption[],
  },
};

export default function Frame() {
  return (
    <Board
      columns={[
        [
          { caption: "Question, one answer", post: PRICING },
          { caption: "Question, several answers", post: REMINDERS },
          { caption: "Work done, in words", post: NUMBERS },
        ],
        [
          { caption: "Permission prompt", post: MIGRATE },
          { caption: "Permission prompt, from a task with no bot", post: SIGNIN },
          { caption: "Permission prompt, long command", post: LONG },
        ],
        [
          { caption: "Work done, with a video", post: PORTAL },
          { caption: "Work done, with a picture", post: LAUNCH },
          { caption: "Work to review", post: CSV },
        ],
      ]}
    />
  );
}
