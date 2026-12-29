import type { BotAvatar, PermissionOption, Question } from "@/types/events";

export type BotId = "developer" | "marketer" | "ceo";

export const BOTS: Record<BotId, { name: string; avatar: BotAvatar; preview: string; ago: number; busy?: boolean }> = {
  developer: { name: "Developer", avatar: { shape: "round", hue: 250, colour: "blue" }, preview: "The export is ready for you to look at.", ago: 2 },
  marketer: { name: "Marketer", avatar: { shape: "triangle", hue: 145, colour: "green" }, preview: "The launch post is ready to read.", ago: 18 },
  ceo: { name: "CEO", avatar: { shape: "brain", hue: 25, colour: "red" }, preview: "December closed at $42.3k.", ago: 64 },
};

export type Picture = "portal" | "launch" | "csv";

export type Post = {
  id: string;
  /// The bot that writes it, or none for a task the reader started alone,
  /// which posts under its own title and face.
  bot: BotId | null;
  task?: string;
  age: string;
  text?: string;
  picture?: Picture;
  /// A question's answers, one click each.
  answers?: { label: string; description: string }[];
  /// A question that takes several answers, which needs a Send.
  questions?: Question[];
  permission?: { description: string; command: string; options: PermissionOption[] };
  pr?: { number: number; added: number; removed: number };
};

export const PORTAL: Post = {
  id: "portal",
  bot: "developer",
  task: "Dark mode for the customer portal",
  age: "9m",
  text: "Dark mode is in. The portal follows the customer's own setting, and printed invoices stay white.",
  picture: "portal",
};

export const PRICING: Post = {
  id: "pricing",
  bot: "developer",
  task: "Pricing page: annual plans",
  age: "2m",
  text: "Should the pricing toggle default to annual or monthly billing?",
  answers: [
    { label: "Annual", description: "Lead with the two free months" },
    { label: "Monthly", description: "Lower first price on the page" },
  ],
};

export const SIGNIN: Post = {
  id: "signin-test",
  bot: null,
  task: "Fix the flaky sign-in test",
  age: "6m",
  permission: {
    description: "Run the sign-in test 50 times to see if it still fails",
    command: "pnpm test:e2e sign-in --repeat-each 50",
    options: [
      { id: "once", label: "Allow once", kind: "once", behavior: "allow" },
      { id: "rule", label: "Always allow pnpm test:e2e:*", kind: "always_rule", behavior: "allow" },
      { id: "deny", label: "Deny", kind: "deny", behavior: "deny" },
    ],
  },
};

export const LAUNCH: Post = {
  id: "launch",
  bot: "marketer",
  task: "Launch post for yearly plans",
  age: "18m",
  text: "The launch post is ready to read. I opened with the one invoice a year, since that is what people wrote in about.",
  picture: "launch",
};

export const CSV: Post = {
  id: "csv",
  bot: "developer",
  task: "Export invoices as CSV",
  age: "31m",
  text: "The export is ready for you to look at. It keeps the filters you have on, and 10,000 invoices take two seconds.",
  picture: "csv",
  pr: { number: 212, added: 214, removed: 36 },
};

export const NUMBERS: Post = {
  id: "numbers",
  bot: "ceo",
  age: "1h",
  text: "December closed at **$42.3k** a month, up 8%. Most of it is people moving to Studio. Four customers left, two fewer than in November.",
};

/// Kept off the feed itself: the one question that can't be a single click.
export const REMINDERS: Post = {
  id: "reminders",
  bot: "developer",
  task: "Remind customers before a due date",
  age: "12m",
  questions: [
    {
      question: "Which invoices should never get a reminder?",
      header: "Reminders",
      multiSelect: true,
      freeText: false,
      options: [
        { label: "Under $50", description: null, preview: null },
        { label: "Paid by bank transfer", description: null, preview: null },
        { label: "A customer's first invoice", description: null, preview: null },
      ],
    } as Question,
  ],
};

export const POSTS: Post[] = [PRICING, SIGNIN, PORTAL, LAUNCH, CSV, NUMBERS];
