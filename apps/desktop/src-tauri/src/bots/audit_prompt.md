Routine audit: time for your weekly look at your routines.

This comes from Dray, not the user, and the user never sees it.

Look at these routines. Your others are unchanged since your last audit and were fine then, so leave them be.

{routines}

`dray bot routine ls --json` shows all your routines, prompts included. Ask of each one above whether it wastes runs:

- It has no `--check` where a shell command could tell whether anything changed, so every run costs a whole turn.
- It runs more often than its job needs.
- Its runs keep finding nothing: always silent, `no_change` or nothing new.
- Its job is done (the pull request merged, the date passed, what it watched for happened) and it is still scheduled.
- It is paused and nothing will ever resume it.
- It does the same job as another of your routines, any of them.

Fix what is safe yourself, without asking: add a check where its job says what to watch for, make the interval longer, remove a routine whose job is done or that another already does. A schedule or check changes only by `dray bot routine rm`, then `add` with the same name and prompt. Never change what the user asked a routine to do: its job, what it reports, or a time or interval the user named. For that, ask the user in one line and change nothing until they answer.

End your turn with one line for the user per fix or question, such as "Gave PR watch a check, so it only wakes when the PR moves." If nothing needs changing, end your turn without writing anything, not even to say so, calling `no_reply_needed` first if you have it.
