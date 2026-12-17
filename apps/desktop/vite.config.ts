import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { configDefaults, defineConfig, type Plugin } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;
// Set by `scripts/tauri.mjs`, which is the only place that can know the port
// before either server starts. Absent under a bare `pnpm dev`.
const devPort = Number(process.env.DRAY_DEV_PORT) || 1420;

const url = (path: string) => fileURLToPath(new URL(path, import.meta.url));

/// Stages the Material file icons into `public/` so `/file-icons/<name>.svg`
/// resolves the same way in dev and in a bundle.
///
/// They are ~900 separate SVGs referenced by name at runtime, not imported, so
/// no bundler can see them — copying is the only way they reach the output.
/// `public/file-icons` is generated and gitignored.
///
/// Runs at config load rather than in `buildStart`, and that placement is the
/// point: a dev server started before the directory existed serves 404s for
/// every icon until it is restarted, which reads as "the icons are broken"
/// rather than "the server is stale". Doing it here means merely loading the
/// config is enough. The count check keeps a repeat start near-free.
function fileIcons(): Plugin {
  const from = url("./node_modules/vscode-material-icons/generated/icons");
  const to = url("./public/file-icons");

  const stage = () => {
    try {
      if (readdirSync(to).length === readdirSync(from).length) return;
    } catch {
      // No staged directory yet, which is the case the copy exists for.
    }
    cpSync(from, to, { recursive: true });
  };

  stage();
  return { name: "dray-file-icons", buildStart: stage };
}

/// `tauri dev` loads the page straight off this server, so Tauri puts no CSP
/// on it at all. This gives the dev window the release's own policy as a
/// `<meta>`, so a load the policy blocks fails in dev before it fails in a
/// release.
///
/// Read from tauri.conf.json, never restated. Dev adds only its HMR socket and
/// the hashes of the page's inline scripts (the theme script, React Refresh's
/// preamble), which is what Tauri's build adds for the bundled page. Only the
/// app's own page under `tauri dev`: a demo, or a plain browser on a
/// `dray-serve`, is not the webview this guards.
function devCsp(): Plugin {
  const tauri = !!process.env.TAURI_ENV_PLATFORM;
  return {
    name: "dray-dev-csp",
    apply: "serve",
    transformIndexHtml: {
      order: "post",
      handler(html, ctx) {
        if (!tauri || (ctx.path !== "/" && ctx.path !== "/index.html")) return html;
        const conf = JSON.parse(readFileSync(url("./src-tauri/tauri.conf.json"), "utf8"));
        const policy: Record<string, string> = { ...conf.app.security.csp };
        const hashes = [...html.matchAll(/<script(?![^>]*\bsrc=)[^>]*>([\s\S]*?)<\/script>/g)].map(
          ([, body]) => `'sha256-${createHash("sha256").update(body).digest("base64")}'`,
        );
        policy["script-src"] += ` ${hashes.join(" ")}`;
        policy["connect-src"] += host ? ` ws://${host}:${devPort + 1}` : ` ws://localhost:${devPort}`;
        const changelog = process.env.VITE_DRAY_CHANGELOG_URL;
        if (changelog) policy["connect-src"] += ` ${new URL(changelog).origin}`;
        const content = Object.entries(policy)
          .map(([directive, sources]) => `${directive} ${sources}`)
          .join("; ");
        return html.replace("<head>", `<head>\n    <meta http-equiv="Content-Security-Policy" content="${content}" />`);
      },
    },
  };
}

/// The branch this dev server was started on, for the dev badge to name.
///
/// Read here rather than over the Tauri bridge so `define` can fold it to a
/// constant and it drops out of a production bundle with the badge that reads
/// it — same reason the icon staging above runs at config load, one build step
/// and no runtime spawn. The cost is that it is fixed when the server starts,
/// so switching branches under a running `pnpm tauri dev` leaves the badge
/// stale until restart.
///
/// `null` outside a repository, and for a detached HEAD, where git answers
/// with the word `HEAD` rather than a name.
function devBranch(): string | null {
  try {
    const branch = execFileSync("git", ["rev-parse", "--abbrev-ref", "HEAD"], {
      cwd: url("."),
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
    return branch === "" || branch === "HEAD" ? null : branch;
  } catch {
    return null;
  }
}

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [react(), tailwindcss(), fileIcons(), devCsp()],

  define: { __DEV_BRANCH__: JSON.stringify(devBranch()) },

  resolve: {
    alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
  },

  // The diff-highlighting worker reaches its engine through a conditional
  // `import("shiki/wasm")` — ~600KB of base64, and the path this app takes
  // (`HIGHLIGHT_ENGINE`). The default iife worker build can't code-split, so it
  // would inline that chunk into the worker's own script; `es` keeps it a
  // separate file the worker fetches once it has booted.
  worker: { format: "es" as const },

  test: {
    // `.claude/worktrees` holds live agent worktrees — full checkouts of this
    // repo. Their test files resolve `@` against *this* tree's src, so a stale
    // copy fails against code it was never written for.
    exclude: [...configDefaults.exclude, "**/.claude/**"],
    setupFiles: ["./vitest.setup.ts"],
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri and vite have to agree on one port, so `scripts/tauri.mjs` picks a
  //    free one and hands it to both — this side through the env, tauri's own
  //    through `build.devUrl`. `strictPort` stays: the port is already known to
  //    be free, and letting Vite move off it would leave Tauri loading a URL
  //    nothing is serving. 1420 is only the fallback for `pnpm dev` on its own.
  server: {
    port: devPort,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          // Alongside the server's own, so a second dev build's HMR socket
          // doesn't land on the first one's page.
          port: devPort + 1,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
