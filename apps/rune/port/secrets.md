# secrets

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The secret, grouped-secret, sign-in and vault-unlock cards an agent raises, the saved-secret pickers, and Settings, Vault.

**Commands and events.** Commands: `answer_secret_requests`, `secret_delivery_key`, `seal_secret_for`, `list_secrets`, `save_secret`, `set_secret_always`, `delete_secret`, `vault_status`, `unlock_vault`, `lock_vault`, `change_vault_passphrase`, `reset_vault`. Events: `agent_event` (`secret_requested`, `secret_answered`, `vault_unlock_requested`), `live_state` (`secrets`, `vault`), `vault_changed`, `secrets_changed`. Opening URLs uses the OS opener (native). Passphrases must pass the app's plain-`ws://` refusal in `server_invoke` (app code, keep it).

**Needs.**
- transcript: `Chat.tsx` mounts the cards; `secretCard` groups; the closed-card lines ("Saved X", "Sent X to task", "Asked bot for X", sign-in lines) live in `EventRow.tsx`.
- right-panel: `Crew.tsx` mounts the cards with no autofocus.
- bot-chat: `PartyChip` type and chip. faces: `BotAvatar`. icons: `MachineIcon`, `MachineMark`, `NewBotIcon`.
- kit: Button, Input, Switch, DropdownMenu, Dialog, Tooltip, `useCopied`, `IconToggle`. settings: SettingsCard, CardRow, header action.
- store and wire: `answerSecretCard`, `wakeIfAsleep` (sandboxes), server list. base: `SecretPartiesContext` filled by `App`.

**Cases to match.**
- Card: max 512px, 18px corners, permission-card fill and shadow, key icon, label or name in medium 14px, reason muted, URL shown as host+path with external icon. Opens in the system browser only.
- Decline is an X top right (24px), tooltip "Decline".
- Asker chip (face, title, machine) only when the card sits in another session's chat.
- Value field is masked, not registered with password managers, never held in state, drafted or logged; cleared after send.
- Share disabled until non-blank; "Sharing…" while sending; double submit blocked.
- Saved match: "Use saved NAME" with a chevron split button (only with 2+ rows) and "Paste a new one"; paste has a back arrow.
- Paste with saved ones elsewhere: placeholder "Paste the value, or pick a saved one" with a key+chevron inside the field.
- Vault menu: 320px, max 416px, search "Search N saved", "Likely" group then rest, mono names, machine label on foreign rows, locked rows greyed with lock and unpickable, check on current. Enter takes the first unlocked; Down enters the list; letters stay in the search. After a pick focus lands on the main button.
- Likely rule: shared word that is not a kind word (TOKEN, KEY, API, SECRET, PAT, PASSWORD, ACCESS, AUTH); GH=GITHUB and similar (tests).
- "Use from MACHINE" / "Use NAME from MACHINE" when saved only elsewhere: value sealed there, the app never sees it. "did not open" with a renamed secret says that machine needs updating. Stopped sandbox wakes first.
- "Save to Vault" starts on; "Let agents use it without asking you" off and forces Save on (switch disabled).
- Machine picker beside Save: menu only for a bot's card whose task machine `keeps`; bot's machine first; never a third.
- Locked vault: lock beside the title, passphrase field and "Unlock and share" ("Unlocking…"). Wrong passphrase reddens the field with an icon, no text, and swaps "Paste a new one" for "Forgot passphrase".
- Reset view: machine, secret count, solid red "Reset vault", "Back".
- No passphrase yet: "New passphrase" + "Repeat" + Share in one row; min 8 chars and must match.
- Saving into a locked vault adds a "Vault passphrase" field beside Share.
- Muted footer line, exact: "Kept out of chat and logs." plus "Saved on X.", "Deleted in 24 hours." or "Unsaved ones deleted in 24 hours."
- Errors in red under the card; card stays open.
- Group card: 16px corners, title label or "N secrets", one tile 4px from the edge, a row per name with field, lock toggle and auto toggle, per-row X folding to struck name, "Declined", "Undo". Nothing is sent until Share; card X declines all.
- Group Enter in a filled field moves focus to the next empty one. Autofocus once on the first paste field.
- Group saved row is a field-shaped "Use saved NAME" button opening the picker dialog; search appears above 6 names; rows 32px, max 288px, height held while filtering, current ticked and focused, arrows walk.
- A field answered elsewhere leaves; a late relayed one appears.
- Sign-in card: "Sign in to SERVICE", reason, then one of: "Open HOST" + "Done" half each; device code large centred (20px, tracked), click or button copies, icon turns to check; or steps 1 Open and 2 "Paste the code" + "Send". `www.` stripped from the host.
- Unlock vault card (old servers' `pending.json`): title "Unlock vault" or "Set vault passphrase", server name if remote, names listed; keystore vault shows only a button.
- Secret cards outlive the turn and child; tracked apart from permission asks. `replaced` and `withdrawn` draw no line.
- Server too old: `unknown command` on `vault_status` means no vault; draw no lock and do not use it as a source. Offline reads retry 3 times, 5s apart.
- Settings: card per connected machine, "N secrets"/"No secrets", lock glyph (open, shut, dashed) with tooltip, Unlock or "Set passphrase"/Cancel, menu Change passphrase, Lock, Reset vault; inline forms; reset and delete confirm in the row ("Keep" focused).
- Secret rows: indented 48px, "Saved Mon D, YYYY", auto toggle and Replace/Delete menu; locked dims and removes controls.
- Add/Replace dialog: machine picker (locked disabled), name regex `^[A-Za-z_][A-Za-z0-9_]{0,63}$`, name read-only on Replace, focus starts on the field to type, cannot close while saving. Auto is set after save.
- "Add secret" is disabled when every vault is locked.

**Snapshots.**
- `secret-paste`; `secret-use-saved` with the menu open; `secret-locked-wrong`; `secret-new-passphrase`.
- `secret-group-3` with one declined and one saved.
- `signin-code` and `signin-paste`.
- `vault-unlock`.
- `settings-vault` (open, locked, unset) and `secret-add-dialog`.

**Hard in a native toolkit.**
- A truly secure masked field that no password manager or IME logs; wipe the buffer.
- Menu with a text field inside and custom typeahead handling.
- Field-shaped buttons and split buttons.
