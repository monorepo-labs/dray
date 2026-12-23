# Sandbox plugins

How to plug a sandbox provider into Dray without Dray building it in (#2247). Written so any AI can follow it: read it, read the provider's API docs, write the plugin, test it, add it. Boat, Instabox, Agent37 and E2B stay built in ([byo-boat.md](byo-boat.md)); a plugin then runs the same flow as they do — a sign-ins sandbox, project bases, a fresh sandbox per task, idle stops — and shows wherever they show: Settings › Sandboxes, a project's base, the composer's machine picker, `dray session new --machine <id>`.

[Cubicle's](https://github.com/monorepo-labs/dray-plugin-cubicle) is a complete one, for Cubicle's REST API, written from this page, in its own repo and listed in the marketplace. Copy its shape.

## What a plugin is

A folder holding two things:

- **`plugin.json`**, the manifest: who it is, how to run it, what it can do.
- **A program** answering one command per run: it reads one JSON request on stdin and prints one JSON answer on stdout. Any language. It keeps no state between runs that Dray must know about; anything it needs to find again (a snapshot's id behind its name) it looks up from the provider.

Install it on the Dray server that will hold the provider's key, then connect it:

```bash
dray plugin add cubicle                  # a marketplace name, at the commit its listing pins
dray plugin add ./my-provider            # a folder, or a git URL holding plugin.json at its root
dray sandbox connect myprovider --key-file "$file" # the key, from `dray secret request`
dray plugin ls
dray plugin rm myprovider                # disconnect it first
```

`add` copies the folder into the server's config dir (`plugins/<id>/`; `~/.dray` on a release), so edit your copy and `add` again to update it. Adding one with an id already installed replaces it.

## The manifest

```json
{
  "protocol": 1,
  "kind": "sandbox",
  "id": "myprovider",
  "name": "My Provider",
  "version": "1.0.0",
  "run": ["node", "plugin.mjs"],
  "keyUrl": "https://myprovider.dev/settings/api-keys",
  "image": "ubuntu-24.04",
  "sizes": [
    { "id": "small", "vcpu": 2, "memoryGb": 4 },
    { "id": "medium", "vcpu": 4, "memoryGb": 8 }
  ],
  "defaultSize": "small",
  "commands": ["sizes", "write_file", "fork", "snapshot", "keep_awake"]
}
```

| Field | |
|---|---|
| `protocol` | `1`. A manifest naming another is refused. |
| `kind` | `sandbox`. An issue tracker is `issues`, on the same envelope ([tracker-plugins.md](tracker-plugins.md)). |
| `id` | 2–32 lowercase letters and digits, starting with a letter. No `-`. Not a built-in's (`boat`, `instabox`, `agent37`, `e2b`) or `cloud`, `here`, `local`. |
| `name` | What Settings shows, up to 40 characters. |
| `run` | The command line, run in the plugin's folder. A first word with a `/` is a file in the folder (`./plugin`); otherwise it is looked up on `PATH` (`node`, `python3`, `bash`). |
| `keyUrl` | Optional. Where the reader makes an API key; Connect opens it. |
| `image` | The provider's stock Linux image or template. Dray installs itself on it once and saves that as a snapshot named `dray-image` (or on every box, without `snapshot`). Debian or Ubuntu with `sudo`, `curl` and `bash`. |
| `sizes` | Every size the provider has, smallest first, by its own id. `--size 4cpu-8gb` picks by vCPUs and memory. |
| `defaultSize` | What Dray starts where nobody picked one, and what Dray's image and the sign-ins sandbox are made at. Where a snapshot's copies can only be as large or larger than the box it came from, make this the smallest. |
| `commands` | The optional commands below that it answers. Dray uses only these. |

## Requests and answers

Dray runs the program once per command, with the folder as its working directory, writes one line to stdin and closes it:

```json
{"protocol": 1, "command": "create", "key": "<the reader's API key>", "args": {"name": "acme/app task", "size": "small", "from": {"image": "ubuntu-24.04"}}}
```

The key travels on stdin alone, never argv or the environment. The program prints its answer as the **last line of stdout** that starts with `{`; anything printed before it is ignored, and stderr is only read when no answer came.

```json
{"ok": {"id": "box_123"}}
{"error": {"code": "not_found", "message": "No box box_123"}}
```

Error codes Dray acts on:

| `code` | Means |
|---|---|
| `not_found` | The box or snapshot doesn't exist. A delete answering it counts as done. |
| `bad_key` | The provider refused the key (a 401). |
| `no_access` | The key works but can't do what Dray needs (read-only, no box access). |
| `unreachable` | The provider couldn't be reached. |
| `plan_required` | The reader's plan doesn't start that size; Dray moves to a smaller one. |
| `unsupported` | It can't do what was asked. |

Anything else is shown to the reader as the message, so write the provider's own words there. Never put the key in a message.

Each command has a deadline: reads (`whoami`, `get`, `sizes`, `snapshot_get`, `keep_awake`) a minute, `exec` its `timeout` plus a minute, the rest ten minutes. A program still running then is killed.

### Required commands

| Command | `args` | Answers `ok` | |
|---|---|---|---|
| `whoami` | `{}` | `{"login"?, "org"?}` | Checks the key, and that it may list boxes. `login` and `org` name the account where the provider says. |
| `create` | `{"name", "size", "from"}` | `{"id"}` | `from` is `{"image": "<stock>"}` or `{"snapshot": "<name>"}`, a name `snapshot_save` was given. `name` is a label for people: make it valid and unique for the provider yourself. Answer as soon as the box exists; Dray polls `get` until it runs. Set the provider's own idle stop to 30 minutes where it has one. |
| `get` | `{"id"}` | `{"id", "state"}` | `state` is one of `running`, `starting` (made, booting, waking, stopping), `stopped` (disk kept, a `resume` brings it back), `failed`, `gone` (deleting). An unknown box is `not_found`. |
| `exec` | `{"id", "script", "env", "timeout"}` | `{"exit", "stdout"}` | Runs `script` with `bash -l` as the box's normal user, in its home, with `env` (string values) set, and waits up to `timeout` seconds. `stdout` alone; stderr may be dropped. A command killed by the timeout answers exit `124`. |
| `stop` | `{"id"}` | `{}` | Stops it, disk kept. Keep memory where it costs no more (a pause). |
| `resume` | `{"id"}` | `{}` | Starts a stopped box. One already running is not an error. |
| `delete` | `{"id"}` | `{}` | Deletes it for good. Already gone is `not_found`. A refusal the provider lifts on its own, such as a snapshot still uploading, is waited out here: Dray tries a few times over 20 seconds, then leaves the box. |

**Secrets go through `exec`**: a serve token, an agent's API key, a base's env values. Where the provider records commands (argv, env or output) for others to read, don't pass `script` or `env` that way: upload them as a file only the box's user can read, run the file, and delete it, as [Cubicle's plugin.mjs](https://github.com/monorepo-labs/dray-plugin-cubicle/blob/main/plugin.mjs) does.

### Optional commands

Declare each in `commands`, or Dray never calls it.

| Command | `args` | Answers `ok` | Without it |
|---|---|---|---|
| `sizes` | `{}` | `["small", …]` | The sizes the reader's plan starts now. Without it, every size in the manifest. |
| `write_file` | `{"id", "path", "text"}` | `{}` | Writes `text` to `path` under the user's home, parents made, mode 600. Without it Dray writes files with `exec`. |
| `port` | `{"id", "port"}` | `{"url"}` | A public HTTPS URL that reaches `port` (7317, Dray's server) with no auth of the provider's; Dray's server checks its own token. **Without it Dray reaches the box through Dray's own relay** (`dray server tunnel on` on the box), which needs nothing from the provider. Leave it out where the provider's ports need a token header or a sign-in. |
| `snapshot` | three commands, below | | Saves a box's disk under a name. Without it Dray installs itself on every new box (minutes per task) and keeps a base as a stopped box it `fork`s. |
| `fork` | `{"id", "size"}` | `{"id"}` | A new box at `size` with a copy of box `id`'s disk, which may be stopped. One that fails after its box exists deletes that box, since Dray only learns an id it is given. Without it, a base starts from Dray's image and the sign-ins are copied in. With neither `fork` nor `snapshot`, bases are refused. |
| `resize` | `{"id", "size"}` | `{}` | Moves a box to another size, disk kept. Dray uses it when a base's build runs out of memory. Without it that build fails instead. |
| `keep_awake` | `{"id"}` | `{}` | Pushes the provider's idle stop out; called while a turn or a build runs. Needed where the provider only counts its own API calls as activity. |
| `exec_detached` | `{"id", "script", "env"}` | `{}` | Starts `script` and returns at once. Without it Dray runs it under `setsid` through `exec`. |

`snapshot` is three commands:

| Command | `args` | Answers `ok` |
|---|---|---|
| `snapshot_save` | `{"id", "name"}` | `{}`: starts saving box `id`'s disk as `name`. Disk only, no memory, so copies can be any size the provider allows. Names are Dray's, `dray-image` or `dray-base-<repo>-<tag>`, at most 63 characters of `[a-z0-9-]`. Where the provider addresses snapshots by id, keep the name on it and look it up. |
| `snapshot_get` | `{"name"}` | `{"state"}`: `ready`, `saving`, `failed` (with `error`), or `missing`. The newest of that name. |
| `snapshot_delete` | `{"name"}` | `{}`. None of that name is `not_found`. |

## What Dray does on the box

So you know what `exec` must carry: Dray installs itself from its own `cloud-image.sh` (as root through `sudo`, a few minutes), writes its server's token and files with `write_file` or `exec`, starts its server, and from then on talks to that server, not the provider, except to stop, wake and delete it. Commands Dray runs are bash scripts; some run detached for many minutes (a project's install). A box needs outbound internet. Ports in are only needed where you declare `port`.

## Testing one

Run each command by hand before adding it:

```bash
cd my-provider
key=$(cat "$file")  # the key from `dray secret request`
ask() { printf '{"protocol":1,"command":"%s","key":"%s","args":%s}\n' "$1" "$key" "$2" | node plugin.mjs; }
ask whoami '{}'
ask create '{"name":"plugin test","size":"small","from":{"image":"ubuntu-24.04"}}'
ask get '{"id":"<id>"}'
ask exec '{"id":"<id>","script":"echo \"$A\"; exit 3","env":{"A":"it works"},"timeout":30}'
ask stop '{"id":"<id>"}'; ask resume '{"id":"<id>"}'
ask delete '{"id":"<id>"}'
```

Expect `{"ok":{"exit":3,"stdout":"it works\n"}}` from the `exec`. Then `dray plugin add`, `dray sandbox connect`, and in Settings › Sandboxes sign in and build a base: that runs every command it declares. **Delete every box you make while testing**; a box left running bills the reader.

## The marketplace

The listing lives in [monorepo-labs/dray-plugins](https://github.com/monorepo-labs/dray-plugins) (#2257): one `plugins/<name>.json` per plugin naming its author, its GitHub repo and the commit to install, while the code stays in the author's repo. Its README is the author's guide. A listing PR runs the repo's check, needs one approving review, then merges itself. The check runs on `pull_request` from the PR's base commit, so main's scripts judge it and the PR's files are only read as data; `pull_request_target` would be safer still, but GitHub's default Actions policy blocks it on public repos since December 2026 and every run failed at startup with no jobs. Each merge, and a daily run, publishes `index.json` to GitHub Pages, adding the manifest's `name` and `version`, the icon's URL, and the file Dray installs: the plugin's folder at the pinned commit packed as a `.tar.gz` on the dray-plugins release `plugin-<name>`, one file per commit, with its URL (`archive`), its SHA-256 and `installs`, GitHub's download count summed over the plugin's files. The app, the CLI and drayhq.com/plugins read only that file. No database: the site rebuilds the page every ten minutes.

- **The server reads the listing** ([market.rs](../src-tauri/src/byo_boat/market.rs)), cached five minutes, and turns icons into `data:` URLs so neither the webview's CSP nor a remote client needs GitHub's hosts. An entry whose name, repo, commit or path doesn't read as sound, or that has no release file and hash yet, is dropped on read, the rest kept. `DRAY_PLUGINS_INDEX` points a server at another index, a URL or a file.
- **A name installs the pinned commit's release file**, never a clone of the author's repo: downloaded (20 MB at most), refused unless its SHA-256 is the index's, unpacked with plain files and folders alone and nothing outside the plugin's folder. Downloading from the release is what makes GitHub's count an install count, which is why the app never fetches the repo itself. Its manifest's id must equal the name. `.listing.json` beside the manifest records which commit and who made it, which `SandboxPlugin.listed` reports so Settings › Sandboxes can offer an update.
- **What the reader confirmed is what installs.** Settings and the CLI show the author, the repo and the commit, then send `name@<sha>`; the server refuses where the listing has moved since. The CLI asks y/N, or takes `--yes`.
- **Each kind's page draws its own marketplace**, never a Plugins tab of its own: [PluginMarket](../src/components/settings/PluginMarket.tsx) lists the sandboxes under Settings › Sandboxes' providers, and trackers are rows of [TrackerOffers](../src/components/trackers/TrackerOffers.tsx) on the Issues page and in Settings › Integrations. Both draw installs through [InstallCount](../src/components/InstallCount.tsx), which shows nothing at 0. With no listing it draws nothing.
- The check's rules restate Dray's own manifest checks (`check`, `valid_id`, `RESERVED`) in [scripts/lib.mjs](https://github.com/monorepo-labs/dray-plugins/blob/main/scripts/lib.mjs). **Change one and change the other**, or a listing passes there and fails here at install.

## Dray's side

[plugin.rs](../src-tauri/src/byo_boat/plugin.rs) loads each folder, checks its manifest, runs commands and reads the answers; it answers [`Conn`](../src-tauri/src/byo_boat/sandbox.rs)'s calls as each built-in provider's module does, so nothing in [byo_boat.rs](../src-tauri/src/byo_boat/byo_boat.rs) knows a plugin from a built-in. `Provider::Plugin` carries the id, and is spelled on the wire as the id alone. A plugin's id that isn't installed still parses (a machine's mark outlives its plugin), so its calls say it isn't installed rather than reading as Boat's. Analytics names every plugin `plugin`, never its id. The app lists each server's plugins (`sandbox_plugins`) and keeps a plugin's key on a server that has it installed. The contract test runs a fake plugin ([fake_plugin.py](../src-tauri/src/byo_boat/fake_plugin.py)) through the seam, once with every optional command and once with none.
