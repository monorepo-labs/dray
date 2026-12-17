# How we would like patches made

## Size and scope of a fix
- Narrow: fix the root cause in the function at fault. No refactoring, no renaming, no unrelated cleanup.
- Where one shared helper is the cause (path confinement, token comparison, argument building), fix it there once rather than at each caller.

## Code style
- Match the formatting of the file around the fix. Do not run `cargo fmt` or a formatter over whole files: the code is not formatter-clean, and a reformat buries the fix.
- Comment sparingly: one line on why, only where the code cannot say it. No comment that restates the code.
- A `pub fn` added in Rust gets a one-line `///` doc comment.

## Tests
- Add one regression test that fails before the fix and passes after.
- Rust: in the `#[cfg(test)] mod tests` at the bottom of the file you changed.
- Desktop frontend: a `*.test.ts` beside the file, run with `pnpm test` in `apps/desktop` (vitest, no DOM).
- Site and upload Worker: a `test/*.test.mjs` in the app, run with `pnpm test` there.
- Run that crate's or app's own tests before sending. In `apps/desktop/src-tauri`, use `cargo test --no-default-features --features serve`.

## Branch and commit message
- Against `main`. Conventional Commits subject, at most 50 characters, such as `fix(serve): confine /file to attachments`.
