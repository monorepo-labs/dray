A narrow one fills the line:

| File | Lines | Notes |
|:-----|------:|:-----:|
| `a.rs` | 12 | ok |
| `b.rs` | 1,204 | **big** |

A wide one scrolls:

| Path | What it does | Who reads it | State | Last touched by |
|------|--------------|--------------|-------|-----------------|
| apps/desktop/src-tauri/src/session.rs | Owns the process table, one slot per session, each a child behind its own lock, and decides whether a prompt starts a turn or waits for the one that is running | everyone | done | the queue change |
| lib.rs | Commands | the frontend | done | a rename |
