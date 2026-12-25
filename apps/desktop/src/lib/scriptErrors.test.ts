import { readFileSync } from "node:fs";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn((..._: unknown[]) => Promise.resolve());
vi.mock("@/lib/transport", () => ({ invoke, LOCAL: "local" }));

const { callFailure, ownFrames, reportCallFailure, scriptError, thrownKind } = await import("./scriptErrors");

const V8 = `TypeError: Cannot read properties of undefined (reading 'x') at /Users/sam/acme
    at onClick (http://tauri.localhost/assets/index-Bq3x.js:12:345)
    at Object.send [as go] (https://tauri.localhost/assets/index-Bq3x.js:9:1)
    at new Foo (tauri://localhost/assets/vendor-9a.js:3:4)
    at http://tauri.localhost/assets/index-Bq3x.js:40:7
    at file:///Users/sam/acme/x.js:1:1`;

const WEBKIT = `onClick@tauri://localhost/assets/index-Bq3x.js:12:345
@tauri://localhost/assets/index-Bq3x.js:40:7
dispatchEvent@[native code]
global code@tauri://localhost/assets/index-Bq3x.js:1:1`;

describe("ownFrames", () => {
  it("reads V8 frames from every origin the bundle is served on", () => {
    expect(ownFrames(V8)).toEqual(["onClick@index-Bq3x.js:12:345", "Object.send@index-Bq3x.js:9:1", "Foo@vendor-9a.js:3:4", "@index-Bq3x.js:40:7"]);
  });

  it("reads WebKit frames, which macOS and Linux draw with", () => {
    expect(ownFrames(WEBKIT)).toEqual(["onClick@index-Bq3x.js:12:345", "@index-Bq3x.js:40:7", "@index-Bq3x.js:1:1"]);
  });

  it("drops a dev build's frames and anything else", () => {
    expect(ownFrames("at onClick (http://localhost:1420/src/App.tsx:3:4)\nError: /home/sam/secret")).toEqual([]);
  });

  it("stops at eight", () => {
    expect(ownFrames(Array(12).fill("f@tauri://localhost/assets/a.js:1:2").join("\n"))).toHaveLength(8);
  });
});

describe("scriptError", () => {
  it("names only a built-in class", () => {
    class Custom extends Error {}
    expect(thrownKind(new TypeError("x"))).toBe("type_error");
    expect(thrownKind(new Custom("x"))).toBe("other_error");
    expect(thrownKind("nope")).toBe("string");
    expect(thrownKind({ message: "x" })).toBe("other");
  });

  it("ignores an error event with nothing thrown and no frame of ours", () => {
    expect(scriptError("uncaught", null, { filename: "" })).toBeNull();
    expect(scriptError("uncaught", null, { filename: "tauri://localhost/assets/a.js", lineno: 3, colno: 9 })?.frames).toEqual(["@a.js:3:9"]);
  });

  it("names the command behind a rejection nobody caught", () => {
    reportCallFailure("list_projects", {}, "local", "projects.json is unreadable");
    expect(scriptError("rejection", "projects.json is unreadable")).toEqual({
      kind: "rejection",
      thrown: "string",
      frames: [],
      command: "list_projects",
    });
  });
  it("names no command where two rejected with the same text", () => {
    reportCallFailure("get_session_page", {}, "srv1", "lost the connection to box");
    reportCallFailure("list_projects", {}, "srv1", "lost the connection to box");
    expect(scriptError("rejection", "lost the connection to box")?.command).toBeNull();
  });
});

describe("call failures", () => {
  beforeEach(() => invoke.mockClear());

  it("classes a rejection without keeping it", () => {
    expect(callFailure("cancelled")).toBeNull();
    expect(callFailure("unknown command send_msg")).toBe("unknown_command");
    expect(callFailure("drayhq.com answered 503 Service Unavailable")).toBe("http_5xx");
    expect(callFailure("the archive store answered 404 Not Found")).toBe("http_4xx");
    expect(callFailure("drayhq.com didn't answer in time")).toBe("timeout");
    expect(callFailure("Sam's Mac is not connected")).toBe("unreachable");
    expect(callFailure("Couldn't reach drayhq.com")).toBe("unreachable");
    expect(callFailure("lost the connection to Sam's Mac")).toBe("unreachable");
    expect(callFailure("Sam's box didn't come back in time.")).toBe("timeout");
    expect(callFailure("No such repo /Users/sam/acme")).toBe("refused");
    expect(callFailure(new Error("ipc"))).toBe("ipc");
  });

  it("reports an important command once per class, and never its arguments", () => {
    const args = { sessionId: "s", prompt: "secret plans", cwd: "/Users/sam/acme" };
    reportCallFailure("send_msg", args, "srv1", "Sam's Mac is not connected");
    reportCallFailure("send_msg", args, "srv1", "Sam's Mac is not connected");
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith(
      "track_call_failed",
      { command: "send_msg", class: "unreachable", remote: true, method: null, path: null },
      "local",
    );
  });

  it("passes a cloud call's path on for the server to cut", () => {
    reportCallFailure("cloud_api", { method: "POST", path: "orgs/acme/projects/web/build", body: { env: [] } }, "local", "drayhq.com answered 500");
    expect(invoke.mock.calls[0][1]).toEqual({ command: "cloud_api", class: "http_5xx", remote: false, method: "POST", path: "orgs/acme/projects/web/build" });
  });

  it("never reports being signed out of Dray", () => {
    reportCallFailure("cloud_api", { method: "GET", path: "bots" }, "local", "signed_out");
    // The words `servers.rs` puts a Cloud machine's refusal in.
    const said = /const NO_SIGN_IN: &str = "(.+)";/.exec(readFileSync(new URL("../../src-tauri/src/servers.rs", import.meta.url), "utf8"))![1];
    reportCallFailure("start_cloud_machine", {}, "local", said);
    expect(invoke).not.toHaveBeenCalled();
    expect(scriptError("rejection", "signed_out")).toBeNull();
    expect(scriptError("rejection", said)).toBeNull();
  });

  it("leaves a command off the list alone", () => {
    reportCallFailure("pr_marks", {}, "local", "rate limited");
    expect(invoke).not.toHaveBeenCalled();
  });
});
