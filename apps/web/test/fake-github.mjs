import { createVerify, randomBytes } from "node:crypto";
import { createServer } from "node:http";

/// A stand-in for the GitHub REST calls Dray Cloud's GitHub App makes
/// (https://docs.github.com/en/rest/apps). It checks the app's JWT against
/// `publicKey`, refuses a token request outside the installation or beyond the
/// app's permissions, and lets a token reach only the repos it was minted for,
/// so a call that would fail on GitHub fails here too.
///
/// State the test sets: `repos` (id → {name, installation, unpicked?}), `users`
/// (id → {login, push: Set of repo ids}), `installations` (id → true),
/// `owners` (login → {id, type, installation}) and `admins` (org login → Set
/// of user ids). A token asked for with no repos covers the installation.

const APP_PERMISSIONS = {
  contents: "write",
  pull_requests: "write",
  issues: "write",
  checks: "read",
  statuses: "read",
  actions: "read",
  metadata: "read",
  members: "read",
};
const LEVEL = { read: 1, write: 2 };
const TOKEN_KEYS = new Set(["repositories", "repository_ids", "permissions"]);

export async function fakeGitHub({ appId, publicKey }) {
  const repos = new Map();
  const users = new Map();
  const installations = new Map();
  const owners = new Map();
  const admins = new Map();
  const tokens = new Map();
  const calls = [];

  const ok = (res, status, body) => {
    res.writeHead(status, { "Content-Type": "application/json" });
    res.end(status === 204 ? undefined : JSON.stringify(body));
  };
  const fail = (res, status, message) => ok(res, status, { message, status: String(status) });

  function appAuth(header) {
    const [head, body, sig] = (header ?? "").replace(/^Bearer /, "").split(".");
    if (!sig) return false;
    const good = createVerify("RSA-SHA256").update(`${head}.${body}`).verify(publicKey, Buffer.from(sig, "base64url"));
    if (!good) return false;
    const claims = JSON.parse(Buffer.from(body, "base64url").toString());
    const now = Date.now() / 1000;
    return claims.iss === appId && claims.exp > now && claims.iat <= now && claims.exp - claims.iat <= 600;
  }

  const byName = (name) => [...repos.entries()].find(([, r]) => r.name.toLowerCase() === name.toLowerCase());

  const server = createServer(async (req, res) => {
    let raw = "";
    for await (const chunk of req) raw += chunk;
    const path = new URL(req.url, "http://github").pathname;
    const body = raw ? JSON.parse(raw) : undefined;
    const call = { method: req.method, path, body };
    calls.push(call);
    res.on("finish", () => (call.status = res.statusCode));
    if (req.headers["x-github-api-version"] !== "2022-11-28") return fail(res, 400, "no api version");

    let m;
    if ((m = path.match(/^\/repos\/([^/]+\/[^/]+)\/installation$/)) && req.method === "GET") {
      if (!appAuth(req.headers.authorization)) return fail(res, 401, "A JSON web token could not be decoded");
      const found = byName(m[1]);
      if (!found || !installations.has(found[1].installation)) return fail(res, 404, "Not Found");
      return ok(res, 200, { id: found[1].installation });
    }

    if ((m = path.match(/^\/(orgs|users)\/([^/]+)\/installation$/)) && req.method === "GET") {
      if (!appAuth(req.headers.authorization)) return fail(res, 401, "A JSON web token could not be decoded");
      const owner = owners.get(decodeURIComponent(m[2]).toLowerCase());
      const kind = owner?.type === "Organization" ? "orgs" : "users";
      if (!owner || kind !== m[1] || !installations.has(owner.installation)) return fail(res, 404, "Not Found");
      return ok(res, 200, { id: owner.installation, account: { id: owner.id, login: owner.login, type: owner.type } });
    }

    if ((m = path.match(/^\/app\/installations\/(\d+)\/access_tokens$/)) && req.method === "POST") {
      if (!appAuth(req.headers.authorization)) return fail(res, 401, "A JSON web token could not be decoded");
      const installation = Number(m[1]);
      if (!installations.has(installation)) return fail(res, 404, "Not Found");
      if (Object.keys(body ?? {}).some((k) => !TOKEN_KEYS.has(k))) return fail(res, 422, "unknown key");
      const named = body.repository_ids !== undefined || body.repositories !== undefined;
      const ids = body.repository_ids ?? (body.repositories ?? []).map((n) => {
        const found = [...repos.entries()].find(([, r]) => r.installation === installation && r.name.split("/")[1] === n);
        return found?.[0];
      });
      // `unpicked`: on the installation's account, left out of its repo list.
      if (named && (!ids.length || ids.some((id) => repos.get(id)?.installation !== installation || repos.get(id)?.unpicked))) {
        return fail(res, 422, "There is at least one repository that does not exist or is not accessible");
      }
      const permissions = body.permissions ?? APP_PERMISSIONS;
      for (const [k, v] of Object.entries(permissions)) {
        if (!APP_PERMISSIONS[k] || LEVEL[v] > LEVEL[APP_PERMISSIONS[k]]) {
          return fail(res, 422, `The permissions requested are not granted to this installation.`);
        }
      }
      const token = `ghs_${randomBytes(18).toString("hex")}`;
      const expires_at = new Date(Date.now() + 3600_000).toISOString().replace(/\.\d+Z$/, "Z");
      tokens.set(token, { installation, ids: new Set(ids), permissions, revoked: false });
      return ok(res, 201, { token, expires_at, permissions });
    }

    const auth = (req.headers.authorization ?? "").replace(/^Bearer /, "");
    const held = tokens.get(auth);
    if (!held || held.revoked) return fail(res, 401, "Bad credentials");

    if (path === "/installation/token" && req.method === "DELETE") {
      held.revoked = true;
      return ok(res, 204);
    }
    if ((m = path.match(/^\/user\/(\d+)$/)) && req.method === "GET") {
      const user = users.get(Number(m[1]));
      return user ? ok(res, 200, { id: Number(m[1]), login: user.login }) : fail(res, 404, "Not Found");
    }
    if ((m = path.match(/^\/orgs\/([^/]+)\/memberships\/([^/]+)$/)) && req.method === "GET") {
      if (held.permissions.members !== "read") return fail(res, 403, "Resource not accessible by integration");
      const org = decodeURIComponent(m[1]).toLowerCase();
      if (owners.get(org)?.installation !== held.installation) return fail(res, 404, "Not Found");
      const user = [...users.entries()].find(([, u]) => u.login === decodeURIComponent(m[2]));
      if (!user) return fail(res, 404, "Not Found");
      return ok(res, 200, { state: "active", role: admins.get(org)?.has(user[0]) ? "admin" : "member" });
    }
    const repoOf = (found) => (found && held.ids.has(found[0]) ? found : null);
    if ((m = path.match(/^\/repositories\/(\d+)$/)) && req.method === "GET") {
      const found = repoOf(repos.has(Number(m[1])) ? [Number(m[1]), repos.get(Number(m[1]))] : null);
      return found ? ok(res, 200, { id: found[0], full_name: found[1].name }) : fail(res, 404, "Not Found");
    }
    if ((m = path.match(/^\/repos\/([^/]+\/[^/]+)$/)) && req.method === "GET") {
      const found = repoOf(byName(m[1]));
      return found ? ok(res, 200, { id: found[0], full_name: found[1].name }) : fail(res, 404, "Not Found");
    }
    if ((m = path.match(/^\/repos\/([^/]+\/[^/]+)\/collaborators\/([^/]+)\/permission$/)) && req.method === "GET") {
      const found = repoOf(byName(m[1]));
      if (!found) return fail(res, 404, "Not Found");
      const user = [...users.entries()].find(([, u]) => u.login === decodeURIComponent(m[2]));
      if (!user) return fail(res, 404, "Not Found");
      const push = user[1].push.has(found[0]);
      return ok(res, 200, {
        permission: push ? "write" : "read",
        role_name: push ? "write" : "read",
        user: { login: user[1].login, id: user[0], permissions: { pull: true, push, admin: false } },
      });
    }
    return fail(res, 404, "Not Found");
  });

  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return {
    url: `http://127.0.0.1:${server.address().port}`,
    repos,
    users,
    installations,
    owners,
    admins,
    tokens,
    calls,
    // Keep-alive sockets from the app would hold a plain close open.
    close: () => new Promise((r) => (server.close(r), server.closeAllConnections())),
  };
}
