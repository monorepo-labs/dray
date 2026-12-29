import type { PermissionOption } from "@/types/events";

import { MIGRATE, NUMBERS } from "../_feed2/data";
import { Board } from "../_feed3/timeline";

export const frame = { id: "PhuPm", title: "A3 Like and Reply", width: 1304, of: "frame:feed/timeline" };

const ASKED = { ...MIGRATE, id: "migrate-open" };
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
const post = (id: string) => ({ ...NUMBERS, id });

export default function Frame() {
  return (
    <Board
      columns={[
        [
          { caption: "At rest", post: post("rest") },
          { caption: "Liked", post: post("liked") },
          { caption: "Reply open", post: post("open") },
        ],
        [
          { caption: "Replied", post: post("replied") },
          { caption: "Permission prompt", post: MIGRATE },
          { caption: "Permission prompt, reply open", post: ASKED },
          { caption: "Permission prompt, long command", post: LONG },
        ],
      ]}
      start={{
        liked: { liked: true },
        open: { replying: true, draft: "Which customers grew most?" },
        [ASKED.id]: { replying: true, draft: "Is this the staging database?" },
        replied: { said: ["Which customers grew most?"] },
      }}
    />
  );
}
