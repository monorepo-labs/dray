# Copy to update when "every agent" ships

Dray runs 8 built-in agents (Claude Code, Codex, pi, omp, OpenCode, Grok, fx, Antigravity) plus any ACP agent, custom ones included, added in Settings. Each place below lists the old 7 (no omp, no ACP) unless noted.

`--harness` takes an added ACP agent as `acp:<id>` (e.g. `acp:goose`), once that agent is added in Settings (`resolve_harness` in `apps/desktop/src-tauri/src/orchestration.rs`). Every `--harness` line in the docs should say so.

## CLI help (apps/cli)

- `src/main.rs:340` (`dray session new`) and `src/draft.rs:34` (`dray draft new`): the `--harness` help lists the 8 built-in agents but not `acp:<id>`.

## Site (apps/web)

- `src/app/layout.tsx:21`: the meta description.
- `src/app/page.tsx:32`: the JSON-LD description.
- `src/components/home/Subscriptions.tsx`:
  - `:12-20`: the 7 tiles.
  - `:42`: the "More coming" tile becomes the ACP tile.
- `src/components/home/Faq.tsx:49-50`: "Which agents does Dray support?" (the homepage FAQ and its FAQPage schema).
- `src/app/faq/page.tsx`:
  - `:80`: the agents answer.
  - `:140`: "supported agents".
- `public/llms.txt:3`.
- `src/lib/vs/dray.json:85,87`: Dray's agents row on every /vs page. Competitors there already say "any ACP agent" or "any CLI agent".
- `src/lib/vs/capy.json:30`.
- `src/components/vs/Art.tsx:38`: the "agents" art. No page uses it right now.
- `src/app/opengraph-image.png`: a row of 5 logos. Low priority.

## Docs (apps/docs)

- `blume.config.ts:44`: the docs' llms.txt details.
- `content/index.mdx:6`.
- `content/using-dray/agents.mdx`, the main rewrite:
  - `:3`: says "seven".
  - `:8`: needs ACP and custom agents.
  - `:16-27`: the feature table.
  - `:39-47`: the sign-in table, with `omp login`.
  - No omp section and no ACP or custom agent section.
- `content/get-started/install.mdx`:
  - `:16`.
  - `:142-148`: the install table. omp installs with `curl -fsSL https://omp.sh/install | sh`.
  - `:150`: the Windows note. omp has a PowerShell installer.
- `content/get-started/first-session.mdx:23`.
- `content/cli/sessions.mdx:41`: `--harness`.
- `content/cli/drafts.mdx:25`: `--harness`.
- `content/cli/servers.mdx:40`: says "the seven agents".
- `content/server.mdx:22`.
- `content/settings/accounts.mdx`:
  - `:3`, `:20`, `:41-47`, `:85-98`, `:111`, `:121`.
  - Nothing on adding an ACP agent.
- `content/settings/index.mdx:62`: the Agents tab, with the add-an-ACP-agent control.
- `content/using-dray/composer.mdx`: `:53`, `:71`, `:91-97`, `:116-122`, `:132-138`, `:144-146`.
- `content/using-dray/prompts.mdx:20-26`: the slash-command table.
- `content/using-dray/sessions.mdx:154`: titling.
- `content/reference/data.mdx:66,98-104`.
- `content/get-started/updates.mdx:66`: check whether omp waits mid-turn like pi.
- `STYLE.md:65`: says "six". It's not served.
