import { describe, expect, it, vi } from "vitest";

import { popClosedTab } from "@/lib/tabOrder";

const invoke = vi.fn(async () => 51234);
vi.mock("@/lib/transport", () => ({
  LOCAL: "local",
  invoke: (...args: unknown[]) => invoke(...(args as [])),
  listen: () => Promise.resolve(() => undefined),
  serverOfSession: (id: string) => (id === "remote" ? "vps" : "local"),
}));

const { closeTab, tabKept, reachableUrl, browserTarget, normalizeUrl, pageColour, stoppedServer, profileOf, usualProfile } = await import("@/lib/browser");

type Tab = Parameters<typeof stoppedServer>[0];
const tab = (url: string, error: string | null, loading = false): Tab => ({
  id: 7,
  url,
  title: "",
  favicon: "",
  loading,
  active: true,
  canGoBack: false,
  canGoForward: false,
  error,
});

describe("closeTab", () => {
  it("takes the reader back to a tab kept by Cancel, pressed twice or not", () => {
    const back = vi.fn();
    void closeTab("s", 7, back);
    void closeTab("s", 7);
    tabKept(7);
    expect(back).toHaveBeenCalledOnce();
    expect(popClosedTab("s")).toBeUndefined();
  });

  it("leaves one entry to reopen, however often it was pressed", () => {
    void closeTab("s", 8);
    void closeTab("s", 8);
    expect(popClosedTab("s")?.key).toBe("page:8");
    expect(popClosedTab("s")).toBeUndefined();
  });
});

describe("browserTarget", () => {
  it("reads loopback, .localhost, .local and private LAN hosts as localhost", () => {
    for (const url of [
      "http://localhost:5173/",
      "http://LOCALHOST:3000",
      "http://app.localhost:8080/x",
      "http://127.0.0.1:3000",
      "http://127.4.5.6",
      "http://[::1]:3000/",
      "http://0.0.0.0:8000",
      "http://10.0.0.7:3000",
      "http://172.16.0.1",
      "http://172.31.255.255:80",
      "http://192.168.1.20:5173",
      "http://mac-mini.local:3000",
      "https://dev.local",
    ]) {
      expect(browserTarget(url), url).toBe("localhost");
    }
  });

  it("reads every other http(s) page as a site", () => {
    for (const url of [
      "https://example.com",
      "https://localhost.example.com",
      "http://localhost.evil.test:3000",
      "https://GitHub.com/a/b",
      "http://172.15.0.1",
      "http://172.32.0.1",
      "http://11.0.0.1",
      "http://8.8.8.8",
      "http://[2001:db8::1]/",
      "https://local.example.com",
    ]) {
      expect(browserTarget(url), url).toBe("site");
    }
  });

  it("reports nothing for what is no web page", () => {
    expect(browserTarget("about:blank")).toBeNull();
    expect(browserTarget("data:text/html,hi")).toBeNull();
    expect(browserTarget("not a url")).toBeNull();
    expect(browserTarget("")).toBeNull();
  });

  it("classifies URL-bar input once normalized", () => {
    expect(browserTarget(normalizeUrl("localhost:5173"))).toBe("localhost");
    expect(normalizeUrl("192.168.1.20:5173/app")).toBe("http://192.168.1.20:5173/app");
    expect(normalizeUrl("example.com")).toBe("https://example.com");
    expect(browserTarget(normalizeUrl("[::1]:3000"))).toBe("localhost");
    expect(browserTarget(normalizeUrl("example.com"))).toBe("site");
    expect(browserTarget(normalizeUrl("how to center a div"))).toBe("site");
  });
});

describe("reachableUrl", () => {
  it("forwards a remote session's loopback port, keeping the path", async () => {
    expect(await reachableUrl("remote", "http://127.0.0.1:3000/a?b=1#c")).toBe("http://localhost:51234/a?b=1#c");
    expect(invoke).toHaveBeenLastCalledWith("forward_port", { server: "vps", port: 3000 }, "local");
    await reachableUrl("remote", "http://localhost/");
    expect(invoke).toHaveBeenLastCalledWith("forward_port", { server: "vps", port: 80 }, "local");
  });

  it("leaves local sessions, public hosts and non-URLs alone", async () => {
    invoke.mockClear();
    expect(await reachableUrl("mine", "http://localhost:3000")).toBe("http://localhost:3000");
    expect(await reachableUrl("remote", "https://example.com")).toBe("https://example.com");
    expect(await reachableUrl("remote", "not a url")).toBe("not a url");
    expect(invoke).not.toHaveBeenCalled();
  });
});

describe("stoppedServer", () => {
  it("names the session and real port behind a forward the server dropped", async () => {
    invoke.mockResolvedValueOnce(52011);
    await reachableUrl("remote", "http://localhost:3000");
    const dead = stoppedServer(tab("http://localhost:52011/", "net::ERR_EMPTY_RESPONSE"), "bot");
    expect(dead).toMatchObject({ port: 3000, sessionId: "remote", retrying: false });
  });

  it("reads a refused port on this machine as the browser's own, where nothing recorded it", () => {
    expect(stoppedServer(tab("http://localhost:4000/", "net::ERR_CONNECTION_REFUSED"), "mine")).toMatchObject({
      port: 4000,
      sessionId: "mine",
    });
    // A remote session's browser on this Mac's port: nobody to ask.
    expect(stoppedServer(tab("http://localhost:4000/", "net::ERR_CONNECTION_REFUSED"), "remote")?.sessionId).toBeNull();
  });

  it("ignores other failures, other hosts and healthy pages", () => {
    expect(stoppedServer(tab("http://localhost:4001/", "net::ERR_EMPTY_RESPONSE"), "mine")).toBeNull();
    expect(stoppedServer(tab("https://example.com/", "net::ERR_CONNECTION_REFUSED"), "mine")).toBeNull();
    expect(stoppedServer(tab("http://localhost:4001/", null), "mine")).toBeNull();
  });
});

describe("pageColour", () => {
  it("drops the colour Chromium's error page reports under a stopped server's page", () => {
    const white = "rgb(255, 255, 255)";
    expect(pageColour({ ...tab("http://localhost:4002/", "net::ERR_CONNECTION_REFUSED"), background: white }, "mine")).toBeNull();
    expect(pageColour({ ...tab("http://localhost:4002/", null), background: white }, "mine")).toBe(white);
  });
});

describe("profileOf", () => {
  const profiles = [
    { id: "default", name: "Default" },
    { id: "work", name: "Work" },
  ];

  it("puts every session on the shared profile by default", () => {
    expect(profileOf({ perTask: false, profiles, sessions: {}, spaces: {} }, "a")).toBe("default");
  });

  it("gives each session its own under the per-task setting", () => {
    expect(profileOf({ perTask: true, profiles, sessions: {}, spaces: {} }, "a")).toBe("task");
  });

  it("lets a pick win over the setting either way", () => {
    const sessions = { a: "work", b: "task" };
    expect(profileOf({ perTask: true, profiles, sessions, spaces: {} }, "a")).toBe("work");
    expect(profileOf({ perTask: false, profiles, sessions, spaces: {} }, "b")).toBe("task");
  });

  it("reads a pick of a deleted profile as no pick", () => {
    expect(profileOf({ perTask: false, profiles, sessions: { a: "gone" }, spaces: {} }, "a")).toBe("default");
  });

  it("puts a session with no pick on its space's profile, over the setting", () => {
    const spaces = { Client: "work", Lab: "task" };
    const state = { perTask: true, profiles, sessions: { b: "default" }, spaces };
    expect(profileOf(state, "a", "Client")).toBe("work");
    expect(profileOf(state, "b", "Client")).toBe("default");
    expect(profileOf({ ...state, perTask: false }, "a", "Lab")).toBe("task");
    expect(profileOf(state, "a", null)).toBe("task");
  });

  it("reads a space's deleted profile as none", () => {
    const state = { perTask: false, profiles, sessions: {}, spaces: { Client: "gone" } };
    expect(usualProfile(state, "Client")).toBe("default");
  });
});
