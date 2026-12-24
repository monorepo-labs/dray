import { expect, test } from "vitest";

import UpdateRow from "@/components/UpdateRow";
import { find } from "@/test/find";

const row = (manual: "idle" | "install_failed" | "relaunch_failed") =>
  UpdateRow({ status: null, blocked: false, manual, onInstall: () => {} });

/// The offer goes when a later check fails part way, and the footer was drawn
/// round nothing.
test("a failed install says so once its offer is gone", () => {
  expect(find(row("install_failed"), (p) => p.text === "Couldn't install the update.")).not.toBeNull();
  expect(find(row("relaunch_failed"), (p) => p.text === "Update installed. Quit and open Dray again.")).not.toBeNull();
  expect(row("idle")).toBeNull();
});
