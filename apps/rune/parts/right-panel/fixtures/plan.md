## Retry the failed upload

The upload dies when the socket drops. Two changes fix it.

1. Keep the part list in `upload.rs`, so a retry starts at the part that failed.
2. Wait 1s, 2s, then 4s between tries, and give up after three.

### What stays the same

- The wire: no new command.
- The **progress bar**, which already reads the part count.

```rust
fn next_wait(tries: u32) -> Duration {
    Duration::from_secs(1 << tries.min(2))
}
```

I'll test it with the network cut halfway through a 40MB file.
