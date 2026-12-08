# Antigravity fixtures

Real `agy acp` traffic, agy 1.5.26 on Linux, a free personal Google account, Gemini 4 Hydrogen at Low unless noted. `>>` is a line Dray (a capture script) wrote, `<<` one agy wrote.

- `live_turn.jsonl` — `session/new`, `thought_level` and `mode` set, one prompt: `read_file`, `edit_file`, `write_file`, `run_command`, then text. Every `tool_call` opens with its whole input; an edit closes with a `diff` of both sides.
- `permission_allow.jsonl`, `permission_deny.jsonl` — `default` mode, a `touch` that asks. The request's id is the **string** `"1"`; options are `allow`/`deny`. A denied command closes `failed` with agy's refusal as `rawOutput`, and the read after it opens already `failed`.
- `cancel.jsonl` — `session/cancel` while a `sleep 30` runs: a bare `failed` update, the `cancelled` answer, then the same call's `failed` again whole.
- `steer.jsonl` — a second `session/prompt` mid-turn: agy answers the first `end_turn` at once and finishes the work under the second.
- `resume.jsonl`, `fork.jsonl` — `session/resume` and `session/fork` of `live_turn`'s conversation in a fresh process; both remember it.
- `verification_required.jsonl` — a signed-in account not yet past Google's eligibility check: the turn's only text is "⚠ Verification Required", answered `end_turn`.
- `ask_question.jsonl` — agy's `ask_question` tool over ACP: no request reaches the client; agy prints the question as text, leaves the call `pending` and ends the turn.
- `models.txt` — `agy models` on the same account.
