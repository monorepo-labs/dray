# Secrets

**An agent asks for a token or password with `dray secret request`, and the value never enters chat** (#1578). Modelled on T3 Code's `request_secret` (pingdotgg/t3code#15907, #24809), delivered as a grant the agent reads with `dray secret get`.

- `dray secret request NAME --reason … [--label …] [--url …]` logs `secret_requested` in the calling session and answers at once. The agent is told to end its turn. Its card is open until a `secret_answered` with the same `request_id` closes it.
- The card ([SecretRequest.tsx](../src/components/chat/SecretRequest.tsx)) draws from `buildTranscript`'s `pendingAsks`, so it shows in the chat, a bot chat and the crew column alike. Masked text rather than a password field, autofill attributes off, so no password manager saves or fills it. The URL opens in the system browser, never the session's: the agent can drive that one.
- `answer_secret_request` (serve wire only) takes the value to the session's own server. A one-time value stays in that server's memory behind a **grant** (`NAME-<uuid>`); with Save to Vault it is sealed into `<home>/secrets/vault/NAME` (below). The agent learns the grant in a hidden prompt (`send_review`) and reads the value with `NAME="$(dray secret get <grant>)"` inside its own command, so its sandbox and approvals still apply.
- **This keeps a secret out of chat; it does not hide it from the agent**, which can print what it reads. The card says so.
- A grant reads for 24 hours, or until the server restarts: grants live in memory alone, so the agent asks again after either. Saved ones stay until Settings → Vault deletes them, and reach a task only through `request` (below). `dray secret get NAME` answers for an always-allowed name alone: answering for any saved one let an agent skip the card the user had not waived. `GetSecret` and `ListSecrets` are `this_machine_only`: a grant is this machine's.

## The vault

**No secret is a plain file** (#1876). Every saved value is sealed with ChaCha20-Poly1305 under one random 256-bit key per home, its name bound in, so a file moved onto another name fails to open ([vault.rs](../src-tauri/src/vault.rs)). Where that key lives is the keeper, recorded in `secrets/vault.json` so a later start never asks another:

| Where | Keeper | Locks |
|---|---|---|
| Mac release | login Keychain, item `Dray vault` | never |
| Mac dev build | `secrets/vault.key`, `0600` | never |
| Windows | Credential Manager, `Dray vault:<home>` | never |
| Linux desktop | Secret Service, `application=dray` | never |
| `dray-serve`, or a desktop with no keyring | a passphrase | after every restart |

- **A Mac dev build keeps the key in a file** for the reason `issues.rs` gives for Linear's key: the Keychain grants access per binary, and every rebuild is a new one, so it would ask on every launch.
- **A passphrase wraps the key, never makes it**: Argon2id (64 MiB, 3 passes) stretches it into a key that seals the vault key in `vault.json`. Changing it later would re-wrap one key. A keystore that never answered on a home that never used one falls back to a passphrase; one that answered before is retried, never replaced, since a fresh key would orphan everything sealed.
- **A passphrase vault starts with none** (`no_passphrase`) and takes one on its first save: the secret card and Settings' Add show Vault passphrase and Repeat under the switches while saving, and `answer_secret_request(s)` and `save_secret` carry `passphrase`. A one-time value needs no vault.
- **Names stay readable while locked; values never do.** The sealed files are named for their secrets, so a locked vault still lists them, and Settings → Vault and the card's Use saved still show them.
- **Locked, an ask for a name the vault holds waits behind an Unlock vault card** ([VaultUnlock.tsx](../src/components/chat/VaultUnlock.tsx)), and only then (`needs_unlock`: the name, or the alias picked for it, is saved here). An ask for anything else draws its ordinary card, which another machine's Use from or a paste answers without unlocking; only a save from it asks to unlock. `request` logs `vault_unlock_requested` in the chat (one per chat, kept in `pending.json` with the secret cards, so `live_state` and the asking flags carry it), writes the ask to `waiting.json` (names alone), and tells the CLI `locked`, which tells the agent to end its turn. `unlock_vault` closes every unlock card with `secret_answered`/`unlocked` (no row) and sends each held ask through `request` again: names left to the reader draw their cards, and an Auto name reaches its agent as a hidden prompt with its grant.
- A bot's relayed ask on a locked bot machine draws the unlock card in the bot's chat and comes round again on the next collect. A task's machine locked stops nothing: what it receives is one-time, in memory.
- **The server's row shows the lock**: `live_state` carries `vault`, `vault_changed` moves it, and Settings → Servers puts Vault locked on the row, which opens the passphrase field under it ([serverVault.ts](../src/lib/serverVault.ts)). Settings → Vault shows the same field over the list.
- **A keystore that did not answer in 20 seconds is asked again, never given up on**: the read runs on past the wait, so a Keychain prompt answered late (on another Space, say) still opens the vault, and only one prompt is ever up at a time (`keystore::asking`). Unlock on a keystore vault is a button with no field: `unlock_vault` with an empty passphrase re-asks the keystore, or waits on the prompt already up. Whatever opens the vault, the asks held behind it go ahead (`vault::opened`).
- **Plain files from before are sealed on the first start that has the key** — at once on a keystore, at the first unlock or passphrase on a server — and deleted. Deleting does not scrub disk blocks or snapshots, so rotate anything that mattered. One-time files are deleted at start. A server holding plain files and no passphrase asks for one with the same card before handing any over.
- **An agent's own sign-in key is not a vault secret** (`save_for_agent`, `secrets/agent/`): Claude's `apiKeyHelper` cats it, and a sealed key would read only through a running, unlocked server, so a passphrase server restarting would sign the agent out. It stays a `0600` file, as Codex's and pi's keys do in their own stores, masked but not listed in Settings › Vault. A build before #1876 put Claude's in `saved/`; where Claude's helper reads that file (`accounts::key_helper_reads`), start copies it to `agent/` and re-points the helper before migration seals the original, so a key saved under that name by hand stays an ordinary secret.
- **`dray secret get` is v48**, and every `RequestSecret` goes out as v48 with it: an older CLI would tell its agent to `cat` a path that no longer exists, so the socket refuses one with "run `dray update`".
- **A passphrase never crosses a network in plain text**: `server_invoke` refuses any call carrying one to a `ws://` address that is neither loopback nor a Tailscale peer (`in_the_clear`). SSH tunnels, Tailscale and Remote access's `wss://` all pass.
- **Masked fields are text with `-webkit-text-security`**, so no password manager offers to save one, and a password field where the engine lacks it (`MASKED_INPUT_TYPE`).
- Phones draw no unlock card yet and know no `passphrase`; a phone's save on a server with no passphrase answers with the server's words.

## Use from another machine

**A card for a name saved on another machine the app reaches offers "Use from Mac"** (or that server's name), where its own machine has none by that name or near it ([serverSecrets.ts](../src/lib/serverSecrets.ts) reads every connected machine's names, this one first). One tap, and the value goes from the machine keeping it to the one that asked, sealed end to end (`vault::transfer`): the asking machine mints an X25519 key for that card (`secret_delivery_key`, memory only, one use, ten minutes), the keeping machine seals the value to it (`seal_secret_for`), and the app carries the sealed value back in `answer_secret_requests` (`sealed`, `machine`). The app never sees the value, and no machine needs to reach another.

- **The asking machine keeps it in memory alone**: a one-time grant, never the vault, whatever the switches say, so the card hides them. The line it leaves is "Used NAME from Mac" (`machine` on `secret_answered`).
- **The tap is the consent.** The keeping machine seals for any key a client hands it, which gives a client no more than it has already: one able to call it can start an agent there that reads the same secret.
- A locked keeping machine answers "the vault on that machine is locked", which the app words with the machine's name; its row's lock opens it. A locked asking machine stops nothing, since nothing is written there.
- **A card asking for several names offers it per row** (`useElsewhere`): a row saved elsewhere reads Use from that machine, with Paste a new one beside it and no Save or Auto, and Share seals each such row before the one answer goes.
- **A bot's card for a task on another machine offers it too, and the value goes to the task's machine, not the bot's.** `secret_delivery_key` on the bot's machine sees the card is relayed and asks the task's machine for the key (`relayed_delivery_key`). The bot's machine carries the sealed value through `answer_relayed` into `secret_deliver_many` (`Delivery.sealed`; `secret_deliver` takes none), and the task's machine opens it with its own key into a one-time grant. A task's machine too old to mint a key answers the card with "needs updating".

## Several in one card

**`dray secret request A B C --reason …` asks for several names in one card** (protocol v35, since an older server would card the first alone and answer like success). Each name is still its own `secret_requested`, with its own request id, grant and answer; what joins them is `group`, one id shared by the names asked together. So everything per name above holds per field: a name agents may use without asking is handed over at once and left off the card, Use saved, the closest match and the ⌄ are per field, and `cancel` takes one name back.

- `secretCard` ([transcript.ts](../src/lib/transcript.ts)) draws a group as one card where its first open ask stands; [SecretGroupRequest](../src/components/chat/SecretRequest.tsx) has a row per name, labelled by the name alone, with the heading `--label` or "N secrets". Rows sit on one tile 4px in from the card's edge (Yogesh's design, in Paper's Secrets page), each with its field and two icon toggles: a filled lock for Save to Vault, the sidebar's New bot glyph for Auto, the same toggle Settings → Vault uses. Each row's × declines that name alone; it folds to the struck-out name with Undo and goes out with Share, so the agent still hears about the whole card in one message ("They declined B"). Share waits on every pasted field not declined, and the card's own × declines it whole.
- The card answers through `answer_secret_requests` (serve wire only), every field at once: all are checked before any value is saved or granted, then the agent gets **one** hidden prompt naming each grant. `answer_secret_request` is the same path with one field, and keeps its prompts word for word.
- A bot's task asks the same way. `BotAsk` carries the group, so the bot's chat draws one card, and the answer crosses as one `secret_deliver_many`, which tells the task of them all in one prompt. One field alone still goes as `secret_deliver`.
- A client that knows no groups draws one card per name and answers each on its own, one prompt each. Both phones group.

## Saved, and used without asking

- **A name already saved here** puts `saved` on the card, which then offers Use saved NAME in one click above the paste field. The agent gets a grant for it in the same hidden prompt, read with `dray secret get`.
- **Let agents use it without asking** (on the card beside Save to Vault, and per row in Settings → Vault) puts the name in `<home>/secrets/always.json`. It implies Save to Vault, since only a kept secret can be handed over later. A later `dray secret request NAME` then posts no card: it logs `secret_answered` with `auto` (drawn as "Used saved NAME without asking") and answers the CLI with a grant, so the agent carries on in the same turn. Deleting the secret drops it from the list.

## Offering a saved one

- The card carries `saved_names` (every name saved on the machine that answers) and `closest`: the name asked for where saved, else the one picked for it before (`aliases.json`, names alone), else the nearest by words (`closest_name`: GH reads as GITHUB, and two names must share a word that is not TOKEN, KEY, API and the like). It opens on Use saved CLOSEST, with a ⌄ for any other saved one and Paste a new one beside it; pasting has a Use saved back button.
- The ⌄ opens a dialog on the desktop ([SecretPicker.tsx](../src/components/chat/SecretPicker.tsx)) and a bottom sheet on Android, never a dropdown, which stopped reading at ten names. Picking a name only makes it the card's Use saved. Past `SECRET_SEARCH_AFTER` (6) saved names it opens with a search, every word matched in the name with `_` read as a space; [secretPicker.ts](../src/lib/secretPicker.ts) and Android's `model/Secrets.kt` say it twice, and iOS keeps the same number.
- Using a saved one under another name answers with `from` and records the alias, so the next request for that name offers, or with Auto hands over, the same one. The agent always gets it under the name it asked for. Auto (the switch the reader sees; `always` on the wire) belongs to the saved secret used.
- Prompts and the skill tell agents to run `dray secret ls` and ask by a saved name where one fits. A bot's task on another machine lists its own machine's names there, not the bot's; the card's nearest match covers that.
- The card names who is asking only when it sits in someone else's chat: a bot's chat showing its task's ask gets the task's chip above the title, with the server mark for a task elsewhere. In its own chat the chat is the asker, so there is no chip and Decline sits beside the title. The card is Yogesh's own design (18px corners, the permission card's fill and ring, a Share button with a shield-check, a solid key before the title, Decline an × at the top right, switches "Save to Vault" and "Let agents use it without asking you"); Settings calls the second Auto. While pasting, a muted line under the card (`lifeLine`) says the value is kept out of chat and logs — no stronger, since the agent can read the value with `dray secret get` and print it — and how long it lives, following the switches: gone in 24 hours or on a restart, saved on this machine, or for a relayed task 24 hours on its machine or until it restarts. Use saved draws none. Change it with the server's rules, not apart from them. The lines a closed card leaves are "Started a new task"'s size, open on the same solid key, and use its `PartyChip`.
- Settings → Vault shows one machine at a time, picked at the top, each row with Auto and a ⋯ for Replace and Delete. [secrets.html](../demo/secrets.html) mounts all of it.

## A bot's tasks use the bot's machine

A task the user started keeps its own machine's secrets. **A task in a bot's tree on another machine uses the bot's machine's** (`bot_root`: it, or a task above it on that machine, is `remote_reports::owed`), so one bot holds one vault for every machine it runs work on.

- The task still runs `dray secret request`. Its server posts no card: it logs `secret_requested` with `bot`, drawn in the task's chat as "Asked for NAME in the bot's chat", and keeps it in `pending.json`, left out of `live_state` and the asking flags.
- The bot's server collects those asks with the task's reports (`parent_reports` answers `secrets`, every 10s) and checks its own vault. A name agents may use without asking goes straight back; anything else draws the card in the bot's chat, carrying `task` (title, machine, and the task's request id).
- The answer goes back with `secret_deliver` over `machines::call_private`, which refuses a plain `ws://` address off the host: SSH forwards and `wss://` only. The task's server holds the value as the usual one-time grant and tells the task to read it with `dray secret get`. Save to Vault and the switch keep the value on the bot's machine, never the task's.
- Each delivery is a line in the bot's chat, "Sent GH_TOKEN to <task>", never the value. Like every secret line, it sits outside the folded tool-call group (`turn.cards`).
- One switch covers both: a name agents may use without asking on the bot's machine reaches that bot's tasks on any machine with no card.
- **A task's machine that can't be reached never strands its card.** A decline closes the card at once and is held in `held.json` beside `pending.json` (ids alone), sent at the bot's server's next collect from that machine (`flush_held`) and dropped if the machine refuses it or leaves the tracked list (`forget_held`): a task gone answers Ok. A collect skips an ask whose decline is held, so it is never carded twice. A value can't wait, so it wakes a stopped Boat task machine first (`wake_if_stopped`) and keeps the card open with the reason where nothing could reach it. A decline never wakes a machine.

## Why logged, unlike a permission card

A permission card is answered to the child that asked, so it dies with the child and is never persisted. A secret's answer goes to a grant and a fresh prompt, so the card outlives the turn, the child and a restart. `pending.json` in `secrets/` holds every open card's event (never a value): `answer_secret_request` checks it, `live_state` carries it as `secrets`, and the stall judge counts it as asking. A client keeps those ids in `secretAsks`, apart from `asksBySession`, since a turn ending or a task set draining strands permission asks and must not strand these. Settle and delete drop a session's cards.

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
