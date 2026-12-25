import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, expect, it, vi } from "vitest";

const given: ReactNode[] = [];
vi.mock("border-beam", () => ({
  BorderBeam: ({ children }: { children: ReactNode }) => {
    given.push(children);
    return null;
  },
}));
vi.mock("@/hooks/useTheme", () => ({ useTheme: () => ({ resolvedMode: "light" }) }));

import AgentBeam from "@/components/browser/AgentBeam";

beforeEach(() => void given.splice(0));

// `BorderBeam` sets state from an effect keyed on its children, so new ones on
// each render leave React an update after every commit, and 50 such commits in
// a row are its "Maximum update depth exceeded" (#2715).
it.each([
  ["a tab's beam", <AgentBeam active />, <AgentBeam active={false} />],
  ["the dictation beam", <AgentBeam active={false} level={0} />, <AgentBeam active level={0.5} />],
])("gives %s the same children on every render", (_, first, second) => {
  renderToStaticMarkup(first);
  renderToStaticMarkup(second);
  expect(given).toHaveLength(2);
  expect(given[1]).toBe(given[0]);
});
