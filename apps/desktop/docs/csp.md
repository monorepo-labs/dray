# Content security policy

**The webview runs under a CSP, set once in [tauri.conf.json](../src-tauri/tauri.conf.json)'s `app.security.csp`** (#2021). Before it, a script that got into the page — Markdown from an agent, a repo file, a PR or issue body — could call every Tauri command. Markdown is sanitized too (`defaultRehypePlugins.sanitize` in [markdownPlugins.ts](../src/lib/markdownPlugins.ts)); the CSP is what holds when something gets past that.

**A new host the frontend loads from goes in that object, or it fails in a release.** Each source is there for one reader:

- `script-src 'self' 'wasm-unsafe-eval'`: our own bundle, and Shiki's WASM engine on the main thread. No inline script runs but `index.html`'s theme script, whose hash Tauri's build adds. Nothing in the bundle uses `eval` or `new Function`.
- `style-src 'unsafe-inline'`: **styles need it.** Libraries add `<style>` tags at run time (`@pierre/diffs`, PostHog's survey card, more in the main chunk), which no build-time hash can cover. `dangerousDisableAssetCspModification: ["style-src"]` stops Tauri adding a style nonce, since a nonce present makes the browser ignore `'unsafe-inline'`, and a `<style>` added to `index.html` would add one silently.
- `img-src https:` and local `http:`: images in agent and PR Markdown, avatars (GitHub, Gravatar, Linear, the account's own) and the browser's tab favicons come from any host; a dev server's favicon is plain `http` on `localhost`. A favicon on any other `http` host is refused and draws Dray's mark, as a missing one does.
- `asset:`/`http://asset.localhost` and `drayserver:`/`http://drayserver.localhost` in `img-src` and `media-src`: local files through the asset protocol, a remote server's through Rust. Each pair is the Mac and Linux spelling, then Windows'.
- `connect-src`: `ipc:`/`http://ipc.localhost` is every `invoke`; a blocked one falls back to `postMessage` with an error in the console, so it reads as slow rather than broken. `data:` is `imageCache`'s `fetch` of a data URL. `www.drayhq.com` is the changelog, `*.i.posthog.com` the survey SDK. **The serve wire, the relay and uploads are Rust's**: in the app the webview opens no socket, so `ws:` is absent.
- `frame-src 'none'`: the browser is CEF, a native view, never an iframe.

**PostHog would load a remote script, so it is bundled.** `posthog-js` fetches its survey renderer off PostHog's CDN as a `<script>`; [surveys.ts](../src/lib/surveys.ts) imports `posthog-js/dist/surveys` beside the SDK and sets `disable_external_dependency_loading`.

**Dev enforces the same policy.** Tauri applies no CSP to a `devUrl` page, so `devCsp` in [vite.config.ts](../vite.config.ts) reads the object from `tauri.conf.json` and puts it on `index.html` as a `<meta>` under `tauri dev`, adding the HMR socket and the hashes of the page's inline scripts. Not on demo pages, and not under a bare `pnpm dev`. A release gets it as a response header on the bundled `index.html`, with the theme script's hash added.

**Old WebKit has no `'wasm-unsafe-eval'`.** Safari before 16.4 (a Big Sur or Monterey Mac left on an old Safari) blocks WASM without `'unsafe-eval'`, so code would draw without colours there.

**Checking it:** open the inspector (right-click → Inspect Element) and look for `Refused to …` lines in the console. In the inspector console, `document.body.insertAdjacentHTML("beforeend", '<img src=x onerror="document.title=1">')` must leave the title alone.
