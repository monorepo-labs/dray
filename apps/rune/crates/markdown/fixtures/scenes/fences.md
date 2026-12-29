Rust first:

```rust
/// Runs `f` once the reader has rested.
fn settle(app: &App, wait: Duration) -> Option<u32> {
    let name = format!("{}/{}", app.key, 12); // a comment
    match name.len() { 0 => None, n => Some(n as u32) }
}
```

```ts
export const later = async (ms: number): Promise<void> => new Promise((done) => setTimeout(done, ms)); // a line long enough that it has to scroll sideways in the chat
```

```diff
- const old = 1;
+ const next = 2;
```

```made-up
no such language
```

    indented by four
