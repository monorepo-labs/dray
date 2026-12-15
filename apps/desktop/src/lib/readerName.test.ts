import { describe, expect, it } from "vitest";

import type { DrayUser } from "@/types/events";

import { readerName } from "./readerName";

const user = (name: string, extra: Partial<DrayUser> = {}) => ({ id: "u", name, email: null, username: null, githubLogin: null, image: null, ...extra }) as DrayUser;
const gh = (userName: string, userId = "maya-k") => ({ userId, userName });

describe("readerName", () => {
  it("takes the Dray account's first name over GitHub's", () => {
    expect(readerName(user("Maya Kowalski"), gh("Someone Else"))).toBe("Maya");
  });

  it("keeps a signed-in account's name even where it is the GitHub login", () => {
    expect(readerName(user("maya-k", { githubLogin: "maya-k" }), gh("Maya Kowalski"))).toBe("maya-k");
  });

  it("drops an email's domain, and falls to the username for an empty name", () => {
    expect(readerName(user("maya@pennant.dev"), null)).toBe("maya");
    expect(readerName(user(" ", { username: "maya" }), null)).toBe("maya");
  });

  it("uses GitHub's name only with no Dray account", () => {
    expect(readerName(null, gh("Maya Kowalski"))).toBe("Maya");
  });

  it("reads a GitHub profile naming only its login as no name", () => {
    expect(readerName(null, gh("maya-k"))).toBeNull();
    expect(readerName(null, null)).toBeNull();
  });
});
