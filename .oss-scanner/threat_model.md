# Threat model

## What Dray is
Dray runs coding-agent CLIs (Claude Code, Codex and others) for one person and shows them in a chat UI. A Rust core spawns each agent as a child process, parses its output into events and streams them to clients. The core runs headless as `dray-serve` (`apps/desktop/src-tauri`, built with `--no-default-features --features serve`); the desktop app, the `dray` CLI and the phone apps are its clients. One server belongs to one user, and that user's agents run shell commands on it by design.

Other parts in scope:
- **The relay** (`apps/relay`, wire in `crates/dray-relay`), public at `relay.drayhq.com`. It routes TLS by SNI to servers that dial out to it, and never ends a visitor's TLS.
- **The `dray` CLI** (`apps/cli`, protocol in `crates/dray-proto`), talking to the server over a Unix socket.
- **The site** (`apps/web`, Next.js and Better Auth): accounts, linking servers to an org, Dray Cloud, the vault.
- **The upload Worker** (`apps/upload-worker`), image and video uploads for contributors.
- **The desktop frontend** (`apps/desktop/src`, React in a Tauri webview). Not built in the image, but its source and vitest tests are there.

## Where untrusted input enters
- **The internet, through the relay.** Anyone can reach port 443 and the bridge endpoint. The relay parses ClientHellos (`apps/relay/src/sni.rs`, hand-written), port-80 HTTP heads (`crates/dray-certs`), bridge control JSON and data frames (`crates/dray-relay`), Ed25519 attach challenges (`bridge.rs`) and CSRs (`issuer.rs`). Limits are in `limits.rs` and `guard.rs`. Server addresses are public through CT logs.
- **The serve wire before the token.** `dray-serve` binds `127.0.0.1` only, but with Remote access on, traffic from the relay or Tailscale is decrypted in-process and handed to that listener, so every route is internet-facing. Before auth a peer can send an HTTP head (16 KiB cap, 10s), a WebSocket handshake with an Origin check, and the `{"v","token"}` hello (`serve.rs`). `GET /auth/callback` takes no token and is checked against the sign-in's own state and PKCE verifier (`dray_account.rs`).
- **Share links** (`share.rs`). `dray share` publishes one dev-server port of a session through the relay. The link key (`?dray=`, then a cookie) is checked after TLS ends on the server. A link holder must reach that port and nothing else.
- **Web pages.** Pages in the in-app browser (CEF on the desktop, headless Chromium driven over a pipe in `dray-serve`) are untrusted. Tauri capabilities name the `main` window only, with no remote URLs, so pages should get no IPC.
- **Agent output and repository contents.** Model text, tool results and file contents are rendered as Markdown in the frontend (Streamdown with rehype-raw, then sanitize, then harden: `src/lib/markdownPlugins.ts`). The webview has no CSP (`tauri.conf.json`), so script there reaches every Tauri command. The server also parses git output, `package.json`, `.claude/skills` and agent CLI settings from repos and home.
- **GitHub and Linear data.** PR bodies, reviews, comments and issues, fetched through `gh` and the Linear API, rendered as Markdown. Anyone who can comment on a public repo controls this text. GitLab is not supported.
- **Command arguments built from data**: git refs and paths, `gh` arguments, ssh destinations for Boat sandboxes (`git.rs`, `github.rs`, `ssh.rs`, `boat.rs`).
- **The site's API routes** (`apps/web/src/app/api/**`). `/api/link` and `/api/link/token` (device code), `/api/app/authorize` and `/api/app/token` (PKCE, one-time code), `/api/app/me`, plus cloud, billing and push routes. Tokens are stored as SHA-256 hashes. The vault (`src/lib/cloud/vault.ts`) seals provider keys and project env vars with AES-256-GCM.
- **The upload Worker**: a GitHub token checked against GitHub, then a contributor check, size caps and magic-byte sniffing.

## Trust boundaries that are not bugs
- **Holding the serve token is holding the machine.** A token holder can start agents (shells), read files, forward to any localhost port and relay to other machines. Reports of what a valid token can do are out of scope; ways to get or skip the token are in scope.
- **Same-user processes are trusted.** The orchestration socket (`<DRAY_HOME>/dray.sock`, 0600 in a 0700 dir) trusts any process of the same user, including every agent. `from_session_id` is not authenticated.
- **Agents do what their permission mode allows.** An agent in Auto or Bypass mode running a command from a malicious repo is the user's choice. A mode being bypassed, or an approval card answered without the user, is in scope.
- **The relay operator** can obtain certificates for server names through HTTP-01 (see `apps/relay/README.md`, Trust).
- **Secret masking** (`secrets.rs`, `mask_text`) is best effort; nothing relies on it.
- **Headless Chromium runs `--no-sandbox`** when the server runs as root. Known.

## Components that matter least
- Remote MCP (`mcp/`) is compiled in but off in release builds (`REMOTE_MCP = cfg!(debug_assertions)`). Report it only if a release build is affected.
- Out of scope: `apps/gpui` (unshipped), `apps/island*`, `apps/ios`, `apps/android`, `apps/docs`, `apps/brand-video`, `charts/`, `apps/desktop/demo` and `src/demo`, and `apps/relay/test`. Third-party agent CLIs are out of scope.

## How to exercise it
Everything is built under `/src` with debug info.
- `apps/desktop/src-tauri/target/debug/dray-serve --port 7317`, with `DRAY_HOME=/tmp/h` for a scratch home. The token lands in `/tmp/h/serve-token`. Tests: `cargo test --no-default-features --features serve` there.
- `apps/relay/target/debug/dray-relay` with `RELAY_DEV_CA=/tmp/ca RELAY_STATE_DIR=/tmp/rs HTTPS_PORT=8443 HTTP_PORT=8080` runs offline with a local CA, zone `relay.localhost`. A server attaches when started with `DRAY_RELAY` naming it. Tests: `cargo test` in `apps/relay` and `crates/dray-relay`.
- `apps/cli/target/debug/dray`, with `DRAY_ENDPOINT` or `DRAY_HOME` pointing at a running server. Tests: `cargo test` in `apps/cli` and `crates/dray-proto`.
- Desktop frontend: `pnpm test` in `apps/desktop` (vitest, no DOM), including the Markdown pipeline.
- Site: `pnpm test` in `apps/web`. Database tests need Postgres: `service postgresql start`, then `su postgres -c "psql -c \"create role root superuser login password 'x'\" -c 'create database dray_test owner root'"` and `TEST_DATABASE_URL=postgres://root:x@127.0.0.1/dray_test pnpm test`.
- Upload Worker: `pnpm test` in `apps/upload-worker`.

## How we rate severity
- **Critical**: code execution or full control with no valid credential and no user action. Examples: an unauthenticated path to a serve command, a token leak to the network, script injection into the desktop webview from agent output, repo contents or GitHub text, a share link that reaches the serve wire, signing in as another account on the site.
- **High**: memory corruption or a crash a single unauthenticated client can trigger in the relay (it serves every user). One server reading or hijacking another's relay traffic. `/file` or `/upload` escaping their directories. Reading another account's servers, Cloud machines or vault contents. A permission prompt answered or skipped without the user.
- **Medium**: other unauthenticated denial of service against `dray-serve` or the relay that needs sustained effort. Script injection that cannot reach Tauri IPC. Argument injection into git, gh or ssh that needs an unusual repo or user action. Cross-site issues on the site needing user interaction.
- **Low**: information leaks of non-secret metadata, hardening gaps with no demonstrated path, problems needing another local user account.
- Memory-safety bugs without a working exploit are capped at High. Denial of service is never Critical.
