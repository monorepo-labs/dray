import type { PermissionOption, Question } from "@/types/events";

import * as first from "../_feed/data";
import type { Post } from "../_feed/data";

// The first round's posts, said in fewer words.
export const PRICING: Post = {
  ...first.PRICING,
  age: "4m",
  text: "Open the pricing page on annual or monthly?",
  answers: [
    { label: "Annual", description: "Two months free" },
    { label: "Monthly", description: "Lower first price" },
  ],
};
export const PORTAL: Post = { ...first.PORTAL, age: "3m", text: "Dark mode is in." };
export const LAUNCH: Post = { ...first.LAUNCH, text: "The launch post is ready to read." };
export const CSV: Post = { ...first.CSV, text: "CSV export is ready for you to look at." };
export const NUMBERS: Post = { ...first.NUMBERS, text: "December closed at **$42.3k**, up 8%." };
export const SIGNIN: Post = {
  ...first.SIGNIN,
  permission: { ...first.SIGNIN.permission!, description: "Run the sign-in test 50 times" },
};
export const REMINDERS: Post = {
  ...first.REMINDERS,
  age: "22m",
  questions: [{ ...first.REMINDERS.questions![0], question: "Who should never get a reminder?", freeText: true } as Question],
};
export const MIGRATE: Post = {
  id: "migrate",
  bot: "developer",
  task: "Fix due dates across time zones",
  age: "2m",
  permission: {
    description: "Run the due date migration",
    command: "pnpm db:migrate",
    options: [
      { id: "once", label: "Allow once", kind: "once", behavior: "allow" },
      { id: "rule", label: "Always allow pnpm db:migrate:*", kind: "always_rule", behavior: "allow" },
      { id: "deny", label: "Deny", kind: "deny", behavior: "deny" },
    ] satisfies PermissionOption[],
  },
};

export const POSTS: Post[] = [MIGRATE, PORTAL, PRICING, SIGNIN, LAUNCH, REMINDERS, CSV, NUMBERS];
/// Written to before deciding, and still open.
export const REPLIED = { migrate: { said: ["Is this the staging database?"] } };
