import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { test } from "node:test";
import { errorCode, methodTag, ownFrames, ROUTES, routePattern, scrubEvent, serverRoute, thrownKind } from "../src/lib/errorReport.ts";

const APP = new URL("../src/app", import.meta.url).pathname;

function routesOnDisk(dir = APP) {
  const found = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) found.push(...routesOnDisk(path));
    else if (/^(page\.tsx|route\.tsx?)$/.test(entry.name)) found.push(`/${relative(APP, dir).split(sep).join("/")}`.replace(/\/$/, "") || "/");
  }
  return found;
}

test("ROUTES names every page and route under src/app", () => {
  assert.deepEqual([...ROUTES].sort(), routesOnDisk().sort());
});

test("a path reports as the route it matched, never its ids", () => {
  assert.equal(routePattern("/app/acme/servers"), "/app/[slug]/servers");
  assert.equal(routePattern("/app/account?tab=x#y"), "/app/account");
  assert.equal(routePattern("/app/acme"), "/app/[slug]");
  assert.equal(routePattern("/"), "/");
  assert.equal(routePattern("/vs/cursor"), "/vs/[slug]");
  assert.equal(routePattern("/cloud/done"), "/cloud/done/[[...bought]]");
  assert.equal(routePattern("/cloud/done/pro"), "/cloud/done/[[...bought]]");
  assert.equal(routePattern("/api/auth/callback/google"), "/api/auth/[...all]");
  assert.equal(routePattern("/api/auth"), "other");
  assert.equal(routePattern("/api/app/cloud/orgs/acme/projects/me/repo/build"), "/api/app/cloud/orgs/[org]/projects/[owner]/[repo]/build");
  assert.equal(routePattern("/someone@example.com"), "other");
  assert.equal(routePattern("/app/acme/servers/extra"), "other");
});

test("Next's route path is cut to its pattern, and only a known one passes", () => {
  assert.equal(serverRoute("/app/[slug]/servers/page", "/app/acme/servers"), "/app/[slug]/servers");
  assert.equal(serverRoute("/api/link/route", "/api/link"), "/api/link");
  assert.equal(serverRoute("/page", "/"), "/");
  assert.equal(serverRoute("/(group)/faq/page", "/faq"), "/faq");
  assert.equal(serverRoute(undefined, "/app/acme"), "/app/[slug]");
  assert.equal(serverRoute("/_not-found/page", "/nope/me@example.com"), "other");
});

test("frames keep our own chunks alone, cut to name@file:line:col", () => {
  const site = "https://www.drayhq.com";
  const v8 = [
    "TypeError: boom /Users/me/secret",
    "    at Pricing.onClick (https://www.drayhq.com/_next/static/chunks/app/page-ab12.js:1:234)",
    "    at https://www.drayhq.com/_next/static/chunks/4bd1-9f.js:2:56",
    "    at async Thing.run [as go] (https://www.drayhq.com/_next/static/chunks/c.js:7:8)",
    "    at x (chrome-extension://abc/content.js:1:1)",
    "    at y (https://www.drayhq.com/app/acme/servers:1:1)",
  ].join("\n");
  assert.deepEqual(ownFrames(v8, site), ["Pricing.onClick@chunks/app/page-ab12.js:1:234", "@chunks/4bd1-9f.js:2:56", "Thing.run@chunks/c.js:7:8"]);
  const webkit = "onClick@https://www.drayhq.com/_next/static/chunks/main-1.js:3:4\nx@https://evil.example/y.js:1:1";
  assert.deepEqual(ownFrames(webkit, site), ["onClick@chunks/main-1.js:3:4"]);
  const many = Array.from({ length: 12 }, (_, i) => `    at f (http://localhost:3000/_next/static/chunks/a.js:${i}:1)`).join("\n");
  assert.equal(ownFrames(many, "http://localhost:3000").length, 8);
});

test("another site's Next chunks and URLs inside a message are no frames", () => {
  const site = "https://www.drayhq.com";
  const foreign = [
    "    at f (https://example.com/_next/static/private-project.js:1:2)",
    "g@https://example.com/_next/static/chunks/x.js:3:4",
  ].join("\n");
  assert.deepEqual(ownFrames(foreign, site), []);
  const inMessage = [
    "Error: failed at https://www.drayhq.com/_next/static/chunks/me@example.com.js:1:2",
    "Error: see https://www.drayhq.com/_next/static/x.js:1:2 for details",
    "note https://www.drayhq.com/_next/static/chunks/a.js:1:2",
  ].join("\n");
  assert.deepEqual(ownFrames(inMessage, site), []);
  // The `error` event's own location, as the listener spells it.
  assert.deepEqual(ownFrames("@https://www.drayhq.com/_next/static/chunks/a.js:5:6", site), ["@chunks/a.js:5:6"]);
});

test("what was thrown is a class, and a code only where it is shaped like one", () => {
  assert.equal(thrownKind(new TypeError("x")), "type_error");
  assert.equal(thrownKind("boom"), "string");
  assert.equal(thrownKind({ message: "x" }), "other");
  class DatabaseError extends Error {}
  assert.equal(thrownKind(new DatabaseError("relation missing")), "database_error");
  class Mine extends Error {}
  assert.equal(thrownKind(new Mine("x")), "other_error");
  assert.equal(thrownKind(new DOMException("x", "AbortError")), "abort");

  assert.equal(errorCode(Object.assign(new Error("dup"), { code: "23505" })), "23505");
  assert.equal(errorCode(new TypeError("fetch failed", { cause: { code: "ECONNREFUSED" } })), "ECONNREFUSED");
  assert.equal(errorCode(Object.assign(new Error(), { code: "ERR_INVALID_URL" })), "ERR_INVALID_URL");
  assert.equal(errorCode(Object.assign(new Error(), { code: "user@example.com" })), null);
  assert.equal(errorCode(Object.assign(new Error(), { code: "not_found" })), null);
  assert.equal(errorCode(null), null);
});

test("an unknown method is other", () => {
  assert.equal(methodTag("post"), "POST");
  assert.equal(methodTag("PROPFIND"), "other");
});

test("an error event leaves without the SDK's address properties", () => {
  const page = "https://www.drayhq.com/link?code=ABCD-EFGH&org=acme";
  const captured = {
    uuid: "u",
    event: "error",
    properties: {
      kind: "render",
      thrown: "error",
      frames: ["f@chunks/a.js:1:2"],
      route: "/link",
      boundary: "route",
      source: "site",
      token: "phc_x",
      distinct_id: "019b-anon",
      $session_id: "s",
      $os: "Mac OS X",
      $browser: "Chrome",
      $current_url: page,
      $pathname: "/link",
      $host: "www.drayhq.com",
      $referrer: "https://www.drayhq.com/app/acme/servers",
      $referring_domain: "www.drayhq.com",
      $session_entry_url: page,
      $session_entry_pathname: "/app/acme",
      $prev_pageview_pathname: "/app/acme/servers",
      $initial_person_info: { u: page },
      utm_source: "x",
      gclid: "y",
      title: "acme - Dray",
    },
    $set: { $current_url: page },
    $set_once: { $initial_current_url: page },
  };
  const sent = scrubEvent(captured);
  assert.deepEqual(Object.keys(sent.properties).sort(), ["$browser", "$os", "$session_id", "boundary", "distinct_id", "frames", "kind", "route", "source", "thrown", "token"]);
  assert.equal("$set" in sent || "$set_once" in sent, false);
  assert.equal(JSON.stringify(sent).includes("acme"), false);
  assert.equal(JSON.stringify(sent).includes("ABCD"), false);

  const pageview = { event: "$pageview", properties: { $current_url: "https://www.drayhq.com/?utm_source=x" }, $set: { a: 1 } };
  assert.deepEqual(scrubEvent(pageview), pageview);
});

test("no event carries a sign-in's code or where it goes next", () => {
  const site = "https://www.drayhq.com";
  const properties = {
    $current_url: `${site}/connect/code?user_code=ABCD-EFGH`,
    $referrer: `${site}/login?next=%2Fconnect%2Fcode%3Fuser_code%3DABCD-EFGH`,
    $session_entry_url: `${site}/link?code=ABCD-EFGH#x`,
    $initial_person_info: { u: `${site}/connect?state=ABCD`, r: "$direct" },
    $pathname: "/connect/code",
    when: new Date(0),
    n: 3,
  };
  const sent = scrubEvent({ event: "$pageview", properties, $set_once: { $initial_current_url: properties.$current_url } });
  assert.equal(JSON.stringify(sent).includes("ABCD"), false);
  assert.equal(sent.properties.$current_url, `${site}/connect/code`);
  assert.equal(sent.properties.$initial_person_info.r, "$direct");
  assert.deepEqual([sent.properties.$pathname, sent.properties.when, sent.properties.n], ["/connect/code", properties.when, 3]);
});
