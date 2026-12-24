# Issue tracker plugins

Any issue tracker as a folder with a manifest and a program (#1885, #300): the second kind of plugin, `issues`, beside [sandbox plugins](sandbox-plugins.md). Same envelope, same `dray plugin add`, same marketplace. GitHub, GitLab and Linear stay built in ([issues.md](issues.md)).

**The protocol and how to write one live in the public guide**, [issue-trackers.mdx](../../docs/content/plugins/issue-trackers.mdx), and nowhere else: the copy prompt sends an AI to that page. A rule changed here changes there in the same PR, and `dray plugin check` is where a rule is enforced.

## Dray's side

- **One model.** [plugin.rs](../src-tauri/src/issues/plugin.rs) answers what `linear.rs` and `github.rs` answer (`list`, `get`, `filters`, `update`), in the vocabulary of [issues.rs](../src-tauri/src/issues/issues.rs), so nothing past `IssueTracker`'s dispatch knows a plugin from a built-in. The screens ask the plugin's `commands` before drawing a priority, New issue or a comment box.
- **An issue is `jira:WEB-12` everywhere**: tracker id, `:`, key. No built-in's spelling fits, GitHub's and GitLab's holding a `#` and Linear's no `:`, so the shape alone routes it. In prose the plugin must also be installed (`parse_address`), since prose is full of `word:word`. A bare `#WEB-12` is Linear's first where Linear is connected, else a connected plugin's holding a project keyed `WEB` (`claiming`).
- **An older build can't spell a new tracker**, and one that fails to parse in the session index loses the whole index. So `IssueRef` writes a plugin's `tracker` as `"linear"` and reads it back off the identifier's shape, as GitLab's is.
- **Apps and servers of different ages talk to each other**, a phone updating on its own and the last version's server running on until no agent works. A card's payload carries `trackerName`, so its heading needs nothing else read; the iPhone reads `get_integrations` as each server connects, since a card opens an issue there without the Issues page. An app from before plugins opens a plugin card's row as `jira#1`, which `get_issue` answers with "Update Dray on this device". A server from before them lacks the commands to create, comment and switch trackers: [issueServer.ts](../src/lib/issueServer.ts) says Dray is finishing its update rather than `unknown command`.
- **The sign-in is one credential**, `tracker:<id>` in `credentials.json`, a JSON object of the manifest's fields. Who it belongs to and which project keys it holds sit in `trackers.json`, a file of its own since an older build rewriting `settings.json` drops a field it can't spell. No credential reads as not connected, whatever that file says.
- **The sign-in form is labels and links alone**, for every tracker: a `TrackerField` carries no hint and no placeholder, and what a reader has to know is in the refusal, the plugin's own sentence.
- **Who made it is `maker`**, under the dialog's title and on the row to add. A listing's author, or a git address's owner, is written beside the manifest on install (`.listing.json`) with the page its code is on, and beats the manifest's own `author`, which anybody can write. Only a folder's goes by that.
- **Reading the list of plugins runs none of them.** `get_integrations` is read as the app opens, and a slow plugin must not hold up the others.

## Nothing here trusts a plugin

Each call is a process of its own, in its own process group. What bounds it:

| | |
|---|---|
| Time | 20s a read, 30s a write, 5s for a tag as a prompt goes out, which then goes out as text. The whole group is killed at the end of it. |
| Size | 8 MB on stdout, past which it is stopped at once. The last 32 KB of stderr. |
| At once | Four per plugin, the wait for a turn counted in the deadline. |
| Paging | Five of the plugin's pages an answer, the next cursor handed on with it, and a cursor seen before ends the list. |
| Rate limits | `rate_limited` quiets that plugin alone until `retryAfter`; Dray answers for it meanwhile. |

A row that doesn't read is dropped and the rest are kept; only a page where nothing reads is an error. A field that doesn't read costs itself. `Reader` notes each with its path, and those notes are what `dray plugin check` prints. Every message has the secret fields' values taken out, HTML becomes Markdown through [markup.rs](../src-tauri/src/issues/markup.rs), which keeps no script and no link but http, https and mailto, and an issue's `url` must be http or https, since the app hands it to the system.

A list read is remembered (`seen`), so a tag picked off it needs no second read as the prompt goes out.

**What a call learns belongs to the account it started under** (#2450). `Gate` holds the remembered rows, the rate limit and that account's own folder in the plugin's cache; `connected` takes it before the sign-in, and a reconnect or a disconnect drops it. So a call still running from before writes to a gate nobody reads.

**A plugin's folder is swapped, never deleted and then replaced** (`swap_in`): a running call can make its cache folder again mid-delete, which left a plugin listed with none of its files. On Linux and macOS the two folders trade places in one step (`exchange`), since a program that has only just started still opens its own files by path, and the old version stays where that leaves it, `.adding-*`, for 15 minutes.

## Tests

[fake_tracker](../src-tauri/src/issues/fake_tracker) is a tracker of 3,000 issues whose `mode` field picks how it misbehaves: slow, a crash, not JSON, endless output, a dropped key, a rate limit, bad rows, the wrong shape, a cursor that never moves. [plugin_tests.rs](../src-tauri/src/issues/plugin_tests.rs) runs it through the seam, one hung beside one well. It installs by hand too: `dray plugin add` the folder, token `fake-token`.

## The marketplace

A listed tracker is a row among the others to add, on the Issues page's first screen and in Settings › Integrations ([trackerOffers.ts](../src/lib/trackerOffers.ts)). Its Connect installs it on this machine's server, the one the Issues page reads, and goes straight on to its sign-in ([ConnectDialog](../src/components/trackers/ConnectDialog.tsx)). An installed one keeps Update and Remove behind its row's menu. [Jira](https://github.com/monorepo-labs/dray-plugin-jira) and [Trello](https://github.com/monorepo-labs/dray-plugin-trello) are Dray's own, each in its own repo. dray-plugins' check restates `check_tracker` in [plugin.rs](../src-tauri/src/byo_boat/plugin.rs) (`checkTracker` in its `scripts/lib.mjs`): **change one and change the other**. **A listing of a new kind waits for the release that takes it**: 0.50.0 to 0.51.3 leave a tracker out of Settings, and `dray plugin add` there refuses it with "missing field `image`", installing nothing.
