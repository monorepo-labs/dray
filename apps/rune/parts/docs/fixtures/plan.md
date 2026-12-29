# Moving the settings page

The page still talks to the old wire. Three steps, each its own pull request, and none of them changes what a reader sees.

## Before anything moves

1. Read `lib/transport.ts` end to end.
2. List every command the page sends.
3. Write the ones with **no fixture** down here.

> The server answers `unknown command` for anything it has not heard of, so a missing one shows up as an empty row.

## The order

- Appearance, since it saves nothing on the server
- Agents and their sign-ins
  - one card each
  - the menu last
- Servers

| Tab | Commands | Done |
|---|---|---|
| Appearance | 0 | yes |
| Agents | 14 | no |
| Servers | 22 | no |

```ts
const state = await invoke<OrgLink>("org_link_state");
if (state.linked) show(state.org);
```

See [the wire's own plan](https://drayhq.com/docs) for the frames.
