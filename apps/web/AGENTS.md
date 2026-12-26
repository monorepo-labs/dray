<!-- BEGIN:nextjs-agent-rules -->

## This is NOT the Next.js you know

This version has breaking changes — APIs, conventions, and file structure may all differ from your training data. Read the relevant guide in `node_modules/next/dist/docs/` (resolved from this file's directory; in monorepos the `next` package may not be visible from the repo root) before writing any code. Heed deprecation notices.

This block is written and re-added by `next dev` — verify at `node_modules/next/dist/server/lib/generate-agent-files.js`. Removing it from a diff only re-creates the uncommitted change; committing it with your work keeps the tree clean.

<!-- END:nextjs-agent-rules -->

## Text beside a changing node goes in `LiveText`

A browser's translate swaps each text node for its own `<font>`. React then throws when it removes that node or inserts beside it, and the page crashes to its error screen (#2743). So where text shares its parent with other nodes and it, or a neighbour, changes while the page is open, wrap it in [LiveText](src/components/LiveText.tsx). A string alone in its element is safe: write `` {`Leave ${name}`} ``, not `Leave {name}`.
