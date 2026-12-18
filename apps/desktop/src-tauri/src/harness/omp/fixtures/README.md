# omp fixtures

Real `omp --mode rpc-ui` stdio from **omp 19.8.2**, in the pi fixtures' wrapper:
one `{"dir": "in" | "out" | "err", "t": <ms since spawn>, "line": "<raw JSONL>"}`
per line, both directions. Models through the Vercel AI Gateway
(`alibaba/qwen3.7-flash`, and `anthropic/claude-haiku-5.5` where the model had
to reach for a tool on its own).

Two edits, both cuts: `message_update` lines are dropped, since each carries a
whole snapshot of the message so far and the committed `message_end` is what
the mapper draws; and `available_commands_update` is dropped, since
`commands.json` holds the same list. Home paths are rewritten to `/Users/dev`,
the probe's repo to `/work`. Nothing else is edited.

| file | what it pins |
|---|---|
| `approval_turn.jsonl` | `--approval-mode always-ask`: a `write` held by an `extension_ui_request` `select` with `approval: true` and `toolCallId`, answered `Approve`; the run closing on `agent_end {isTerminal, yielded}` |
| `resume_steer_abort.jsonl` | a resumed session (`--session-id`), a steer into a running bash that omp backgrounds, `agent_end` with `isTerminal: false`, then the promptless run omp opens to hand the result back |
| `abort.jsonl` | `abort_and_restore_queue` mid-tool: `stopReason: "aborted"`, `prompt_result` `status: "aborted"` |
| `slash_commands.jsonl` | built-in commands answering `agentInvoked: false` with `command_output`, and `/compact` as `manual_compaction_*` |
| `ask_form.jsonl` | the `ask` tool, which only `rpc-ui` offers: one `method: "form"` request carrying HTML, answered with `data` |
| `todo.jsonl` | the `todo` tool: arguments are edits, `details.phases` on each result is the list |
| `stream_frames.jsonl` | one `message_update` of each kind from `approval_turn`'s first message, kept here since that file drops them: `toolcall_start` names the call only in `partial` |
| `subagent.jsonl` | `set_subagent_subscription` at `events` (Haiku): a `task` call spawning one detached subagent, its `subagent_lifecycle`, `subagent_progress` and wrapped `subagent_event` lines, collected with `wait`; `message_update` dropped inside `subagent_event` too |
| `models.json` | five rows of `get_available_models`, with and without `thinking.efforts`, text-only and image |
| `commands.json` | `get_available_commands` whole |
