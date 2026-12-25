import { beforeEach, expect, it, vi } from "vitest";

import { clearAttachments, readAttachments, restoreAttachments } from "@/hooks/useAttachments";
import { readDraft, writeDraft } from "@/hooks/useDraft";
import { clearReply, readReply, setReply } from "@/lib/replyTarget";
import type { Attachment, ReplyRef } from "@/types/events";

vi.mock("@/lib/transport", () => ({ LOCAL: "local", invoke: async () => null, listen: async () => () => {} }));

const { giveBack } = await import("@/lib/notSent");

const file = (path: string) => ({ path }) as Attachment;
const reply = (text: string) => ({ eventId: text, text }) as ReplyRef;

beforeEach(() => {
  for (const id of ["a", null]) {
    writeDraft(id, "");
    clearAttachments(id);
    clearReply(id);
  }
});

it("goes back to its own chat, under what was typed there since", () => {
  writeDraft("a", "typed since");
  restoreAttachments("a", [file("/new")]);
  giveBack("a", { message: "lost", attachments: [file("/old")], replyTo: reply("one") });
  expect(readDraft("a")).toBe("typed since\nlost");
  expect(readAttachments("a").map((a) => a.path)).toEqual(["/new", "/old"]);
  expect(readReply("a")).toEqual(reply("one"));
});

it("keeps a reply picked since", () => {
  setReply("a", reply("two"));
  giveBack("a", { message: "lost", attachments: [], replyTo: reply("one") });
  expect(readReply("a")).toEqual(reply("two"));
});

it("puts a new task's words in the New task composer", () => {
  giveBack(null, { message: "task", attachments: [], replyTo: null });
  giveBack(null, { message: "another", attachments: [], replyTo: null });
  expect(readDraft(null)).toBe("task\n\nanother");
});
