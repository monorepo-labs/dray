# Secrets

**An agent asks for a token or password with `dray secret request`, and the value never enters chat** (#1578). Modelled on T3 Code's `request_secret` (pingdotgg/t3code#15907, #24809), file delivery only.

- `dray secret request NAME --reason … [--label …] [--url …]` logs `secret_requested` in the calling session and answers at once. The agent is told to end its turn. Its card is open until a `secret_answered` with the same `request_id` closes it.
- The card ([SecretRequest.tsx](../src/components/chat/SecretRequest.tsx)) draws from `buildTranscript`'s `pendingAsks`, so it shows in the chat, a bot chat and the crew column alike. Masked text rather than a password field, autofill attributes off, so no password manager saves or fills it. The URL opens in the system browser, never the session's: the agent can drive that one.
- `answer_secret_request` (serve wire only) takes the value to the session's own server, which writes it to `<home>/secrets/once/NAME-<id>` or, with Save to Vault, `<home>/secrets/saved/NAME`: `0600` files in `0700` dirs, created with the mode, then renamed over. The agent learns the path in a hidden prompt (`send_review`) and reads it with `NAME="$(cat <path>)"` inside its own command, so its sandbox and approvals still apply.
- **This keeps a secret out of chat; it does not hide it from the agent**, which can read the file. The card says so.
- One-time files are swept a day after they are written, at start and hourly. Saved ones stay until Settings → Vault deletes them, and reach a task only through `request` (below). `dray secret path NAME` answers for an always-allowed name alone: answering for any saved one let an agent skip the card the user had not waived. `SecretPath` and `ListSecrets` are `this_machine_only`: a path is this machine's.

## Several in one card

**`dray secret request A B C --reason …` asks for several names in one card** (protocol v35, since an older server would card the first alone and answer like success). Each name is still its own `secret_requested`, with its own request id, file and answer; what joins them is `group`, one id shared by the names asked together. So everything per name above holds per field: a name agents may use without asking is handed over at once and left off the card, Use saved, the closest match and the ⌄ are per field, and `cancel` takes one name back.

- `secretCard` ([transcript.ts](../src/lib/transcript.ts)) draws a group as one card where its first open ask stands; [SecretGroupRequest](../src/components/chat/SecretRequest.tsx) has a row per name, labelled by the name alone, with the heading `--label` or "N secrets". Rows sit on one tile 4px in from the card's edge (Yogesh's design, in Paper's Secrets page), each with its field and two icon toggles: a filled lock for Save to Vault, the sidebar's New bot glyph for Auto, the same toggle Settings → Vault uses. Each row's × declines that name alone; it folds to the struck-out name with Undo and goes out with Share, so the agent still hears about the whole card in one message ("They declined B"). Share waits on every pasted field not declined, and the card's own × declines it whole.
- The card answers through `answer_secret_requests` (serve wire only), every field at once: all are checked before any file is written, then the agent gets **one** hidden prompt naming each file. `answer_secret_request` is the same path with one field, and keeps its prompts word for word.
- A bot's task asks the same way. `BotAsk` carries the group, so the bot's chat draws one card, and the answer crosses as one `secret_deliver_many`, which tells the task of them all in one prompt. One field alone still goes as `secret_deliver`.
- A client that knows no groups draws one card per name and answers each on its own, one prompt each. Both phones group.

## Sign-in cards

**`dray secret signin SERVICE URL --reason … [--code CODE | --paste]` asks the reader to sign in somewhere** (#2281), for a CLI's browser or device-code login, in place of a secret card the reader typed "done" into. It is a `secret_requested` like any other, carrying `sign_in` (`service`, `code`, `paste`; protocol v48, since an older server would draw a secret card), under a name the CLI makes of the service (GitHub reads `GITHUB_SIGNIN`), which `cancel` takes and a pasted code's file is named by.

- [SignInRequest.tsx](../src/components/chat/SignInRequest.tsx) draws it from `SecretCard`: "Sign in to SERVICE" on the sign-in glyph, the reason, then one of three bodies, Yogesh's finals in Paper's Sign-in card page. A link alone: Open HOST and Done, sharing a row, each half a big enough target. A device code: the code centred in a tile, copied by a click on it or by Copy beside it, then that row. A code to paste back: two numbered steps in a tile running nearly the card's width, 4px off its sides and foot, Open on the first and the field and Send on the second.
- Done answers `answer_secret_requests` with `done`, and the agent is told the reader says they signed in and to check it took. A pasted code goes to a one-time file like a secret's, never kept, never offered or saved in the Vault; a sign-in offers nothing saved and nothing is used without asking. Lines read "Signed in to GitHub", "Sent the Claude sign-in code" and "Declined to sign in to Vercel", `sign_in` on `secret_answered` naming the service; `signed_in` is Done's outcome.
- A bot's task on another machine asks the same way and the card shows in the bot's chat. `BotAsk` carries `sign_in`, and Done crosses as `done` on a `secret_deliver_many` delivery, which `secret_deliver` cannot spell.
- **Android draws the sign-in card** (#2288, [SignInCard.kt](../../android/app/src/main/java/com/yogesh/dray/ui/SignInCard.kt)) on the secret card's frame and 40dp controls, with the same three bodies and lines, Done as the secret card's light button. Its Open takes the system browser.
- iOS and older desktops draw a sign-in as a secret card for now. Its label is the heading with the code in it ("Sign in to GitHub with code 2F14-494A"), and anything shared on a card that takes no code counts as Done, so they can still finish one; a pasted code still reaches the agent as a file.

## Saved, and used without asking

- **A name already saved here** puts `saved` on the card, which then offers Use saved NAME in one click above the paste field. The agent gets the saved file's path in the same hidden prompt.
- **Let agents use it without asking** (on the card beside Save to Vault, and per row in Settings → Vault) puts the name in `<home>/secrets/always.json`. It implies Save to Vault, since only a kept secret can be handed over later. A later `dray secret request NAME` then posts no card: it logs `secret_answered` with `auto` (drawn as "Used saved NAME without asking") and answers the CLI with the path, so the agent carries on in the same turn. Deleting the secret drops it from the list.

## Offering a saved one

- The card carries `saved_names` (every name saved on the machine that answers) and `closest`: the name asked for where saved, else the one picked for it before (`aliases.json`, names alone), else the nearest by words (`closest_name`: GH reads as GITHUB, and two names must share a word that is not TOKEN, KEY, API and the like). It opens on Use saved CLOSEST, with a ⌄ for any other saved one and Paste a new one beside it; pasting has a Use saved back button.
- The ⌄ opens a dialog on the desktop ([SecretPicker.tsx](../src/components/chat/SecretPicker.tsx)) and a bottom sheet on Android, never a dropdown, which stopped reading at ten names. Picking a name only makes it the card's Use saved. Past `SECRET_SEARCH_AFTER` (6) saved names it opens with a search, every word matched in the name with `_` read as a space; [secretPicker.ts](../src/lib/secretPicker.ts) and Android's `model/Secrets.kt` say it twice, and iOS keeps the same number.
- Using a saved one under another name answers with `from` and records the alias, so the next request for that name offers, or with Auto hands over, the same one. The agent always gets it under the name it asked for. Auto (the switch the reader sees; `always` on the wire) belongs to the saved secret used.
- Prompts and the skill tell agents to run `dray secret ls` and ask by a saved name where one fits. A bot's task on another machine lists its own machine's names there, not the bot's; the card's nearest match covers that.
- The card names who is asking only when it sits in someone else's chat: a bot's chat showing its task's ask gets the task's chip above the title, with the server mark for a task elsewhere. In its own chat the chat is the asker, so there is no chip and Decline sits beside the title. The card is Yogesh's own design (18px corners, the permission card's fill and ring, a Share button with a shield-check, a solid key before the title, Decline an × at the top right, switches "Save to Vault" and "Let agents use it without asking you"); Settings calls the second Auto. While pasting, a muted line under the card (`lifeLine`) says the value is kept out of chat and logs — no stronger, since the agent can read the file and print it — and how long it lives, following the switches: deleted in 24 hours, saved on this machine, or for a relayed task 24 hours on its machine. Use saved draws none. Change it with the server's rules, not apart from them. The lines a closed card leaves are "Started a new task"'s size, open on the same solid key, and use its `PartyChip`.
- Settings → Vault shows one machine at a time, picked at the top, each row with Auto and a ⋯ for Replace and Delete. [secrets.html](../demo/secrets.html) mounts all of it.

## A bot's tasks use the bot's machine

A task the user started keeps its own machine's secrets. **A task in a bot's tree on another machine uses the bot's machine's** (`bot_root`: it, or a task above it on that machine, is `remote_reports::owed`), so one bot holds one vault for every machine it runs work on.

- The task still runs `dray secret request`. Its server posts no card: it logs `secret_requested` with `bot`, drawn in the task's chat as "Asked for NAME in the bot's chat", and keeps it in `pending.json`, left out of `live_state` and the asking flags.
- The bot's server collects those asks with the task's reports (`parent_reports` answers `secrets`, every 10s) and checks its own vault. A name agents may use without asking goes straight back; anything else draws the card in the bot's chat, carrying `task` (title, machine, and the task's request id).
- The answer goes back with `secret_deliver` over `machines::call_private`, which refuses a plain `ws://` address off the host: SSH forwards and `wss://` only. The task's server writes the usual one-time `0600` file and tells the task its path. Save to Vault and the switch keep the value on the bot's machine, never the task's.
- Each delivery is a line in the bot's chat, "Sent GH_TOKEN to <task>", never the value. Like every secret line, it sits outside the folded tool-call group (`turn.cards`).
- One switch covers both: a name agents may use without asking on the bot's machine reaches that bot's tasks on any machine with no card.
- **A task's machine that can't be reached never strands its card.** A decline closes the card at once and is held in `held.json` beside `pending.json` (ids alone), sent at the bot's server's next collect from that machine (`flush_held`) and dropped if the machine refuses it or leaves the tracked list (`forget_held`): a task gone answers Ok. A collect skips an ask whose decline is held, so it is never carded twice. A value can't wait, so it wakes a stopped Boat task machine first (`wake_if_stopped`) and keeps the card open with the reason where nothing could reach it. A decline never wakes a machine.

## Why logged, unlike a permission card

A permission card is answered to the child that asked, so it dies with the child and is never persisted. A secret's answer goes to a file and a fresh prompt, so the card outlives the turn, the child and a restart. `pending.json` beside the files holds every open card's event (never a value): `answer_secret_request` checks it, `live_state` carries it as `secrets`, and the stall judge counts it as asking. A client keeps those ids in `secretAsks`, apart from `asksBySession`, since a turn ending or a task set draining strands permission asks and must not strand these. Settle and delete drop a session's cards.

Asking again for a name whose card is still open in that session closes the old one as `replaced`, which draws no row.

## Taking a card back

**`dray secret cancel NAME` closes the calling session's open card for NAME as `withdrawn`** (#1705), so an agent that found another way in never leaves a card for the user to decline. By name, since asking again replaces a card and a name has at most one open per chat. It logs `secret_answered` with `withdrawn` and drops the card from `pending.json`, so every client closes it the way it closes any answered card, and nothing is sent to the agent. `withdrawn` draws no row, like `replaced`: the agent says why in its own reply, and the phones, which draw only `saved`, `declined` and `used`, needed no change. A session finds only its own cards, never another session's, and never a card relayed into a bot's chat from a task: that one is the task's to take back. None open answers `withdrawn: false`, which the CLI says in words and exits 0, since the card is gone either way.

A bot's task on another machine takes back its ask the same way, on its own server. The bot's server learns of it at its next collect (`withdraw_relayed`, every 10s): a card it relayed from that machine whose ask the answer no longer lists is closed as `withdrawn` too. The answer lists every open ask under the tasks it was asked about, and a card the reader answers from here closes under the lock its answer is sent under, so by the time the check holds that lock, a card still open with its ask missing is one the task took back.

## A card whose own server is down

A card drawn in the chat of a session whose server can't be reached (a task's own chat, a permission or question card included) answers the same way in every client: the card closes there at once and the answer is held in memory, sent once that server's socket is back and dropped whatever it answers, since a child that died with its machine has nobody left to tell ([heldAnswers.ts](../src/lib/heldAnswers.ts), `HeldAnswers` on Android, `heldAnswers` in iOS's `Store`). A reconnect's `live_state` leaves a held card out until its answer lands. A secret value is never held: it wakes a stopped sandbox the client can wake first, and fails otherwise.

## Masking is a safety net

`secrets::mask` blanks any value saved here (6 characters or more) out of each event before it is emitted and before it is logged, matching the raw and the JSON-escaped form. A value split across deltas, encoded or reformatted gets through, and the model has already seen whatever a command printed. Nothing relies on it.

## Phones

**Android draws the card and Settings › Vault** (#1604, [SecretCard.kt](../../android/app/src/main/java/com/yogesh/dray/ui/SecretCard.kt), [SecretsSettings.kt](../../android/app/src/main/java/com/yogesh/dray/ui/SecretsSettings.kt)). The card sits in `Store.asks` beside permission cards but survives `strand`, since a turn ending must not drop it; `live_state`'s `secrets` refills it. Its lines sit outside the folds. The phone hides Dray's own kickoff prompt as the desktop does, or the answer's hidden prompt drew as a bubble.

**Android groups them** (#1827): `cardAsks` draws a group where its first open ask stands and `SecretGroupCard` has the desktop card's rows, toggles and per-row ×, answered whole through `answer_secret_requests`, a declined field `{requestId}` alone. It takes iOS's two changes for a phone's width: "Paste a new one" and "Use saved" sit in the name's line, and a row on Use saved gives the lock's slot to its field.

**iOS draws them too** (#1605, [Secrets.swift](../../ios/Dray/Secrets.swift), [PLAN.md](../../ios/PLAN.md)). Its cards sit in `Store.secretAsks`, apart from `asks`, since Dray Island shares that store and has no card for them; the rest follows Android. **It groups** (#1825): `Store.secretCard` is the desktop's `secretCard`, and `SecretGroupAsk` the desktop's grouped card, with two changes for a phone's width: "Paste a new one" and "Use saved" sit in the name's line, and a row on Use saved gives the lock's slot to its field, as Android does, rather than holding it empty.

## Not yet

1Password `op://` references.
