//! A machine's card: its vault's row, the form under it, and its secrets.

use chrono::{DateTime, Local};
use rune::{El, Tx, icon, row, text};
use ui_base::dray_core::vault::{Keeper, VaultState};
use ui_base::icons::{dray, hero, lucide};
use ui_base::kit::{Button, Entry, FieldState, Item, Menu, Size, Variant};
use ui_base::store::time;
use ui_base::{App, fade, type_};
use ui_settings_rows::{CardRow, IconTile, IconToggle, card as settings_card};
use ui_vault::{keep_caret, locked, machine_name, reachable, secret_form, too_many_tries, vault};

use crate::rows::{self, LOCK, LOCK_DASHED, LOCK_OPEN};
use crate::state::{self, Card, Mode, State};
use crate::vaults::{Secret, lock_tip, machine_icon};

const VAULT_MENU: &str = "vault-menu/";
const SECRET_MENU: &str = "secret-menu/";

/// The Keep button of a card's question, or of one of its secrets'.
pub fn keep_key(server: &str, secret: Option<&str>) -> String {
    match secret {
        Some(name) => format!("vault/{server}/{name}/keep"),
        None => format!("vault/{server}/keep"),
    }
}

/// A passphrase form's field, by place.
pub fn value_key(server: &str, i: usize) -> String {
    format!("vault/{server}/value{i}/text")
}

/// What `server`'s vault can do from its menu: be locked, and be reset.
fn can(app: &App, server: &str, count: usize) -> (bool, bool) {
    let Some(vault) = vault(app, server) else {
        return (false, false);
    };
    (
        vault.keeper == Keeper::Passphrase && vault.state == VaultState::Open,
        vault.state != VaultState::NoPassphrase || count > 0,
    )
}

/// "3 secrets".
fn secrets(n: usize) -> String {
    if n == 1 {
        "1 secret".into()
    } else {
        format!("{n} secrets")
    }
}

/// Draws `server`'s card.
pub fn draw(app: &App, state: &State, server: &str) -> El {
    let look = app.look();
    let blank = Card::default();
    let card = state.cards.get(server).unwrap_or(&blank);
    let listed = card.secrets.as_deref().unwrap_or_default();
    let locked = locked(app, server);

    let mut head = CardRow::new(machine_name(app, server))
        .icon(IconTile::new(machine_icon(app, server)).build(look))
        .child(controls(app, server, card));
    if let Some(line) = detail(app, card) {
        head = head.detail(line);
    }
    let open = !card.values.is_empty();
    if open {
        head = head.below(form(app, server, card));
    }
    let error = match state::wait_left(app, server, card.mode) {
        0 => card.error.clone(),
        wait => Some(too_many_tries(wait)),
    };
    if let Some(error) = &error {
        head = head.below(rows::problem(look, error).role("alert"));
    }
    let head = head.build(look).key(format!("vault/{server}/row"));

    let mut parts = vec![if open { head.pb(12.0) } else { head }];
    if !listed.is_empty() {
        let rows = listed.iter().map(|s| secret_row(app, card, server, s, locked));
        parts.push(rune::col().w_full().py(4.0).children(rows));
    }
    let (shown, gone) = (server.to_string(), server.to_string());
    settings_card(look, parts)
        .key(format!("vault/{server}"))
        .on_mount(move |app: &mut App, _: &mut Tx| state::card_shown(app, &shown))
        .on_unmount(move |app: &mut App, _: &mut Tx| state::card_gone(app, &gone))
}

/// A row's controls, 12 apart rather than [`CardRow`]'s own 8.
fn apart(controls: Vec<El>) -> El {
    row().items_center().gap(12.0).children(controls)
}

fn detail(app: &App, card: &Card) -> Option<El> {
    let c = &app.look().c;
    let count = card.secrets.as_ref().map(Vec::len);
    let (words, ink) = match (count, &card.list_error) {
        (Some(n @ 1..), _) if card.mode == Mode::Reset => (format!("{} deleted", secrets(n)), c.destructive),
        (_, Some(error)) => (error.clone(), c.destructive),
        (None, None) => return None,
        (Some(0), None) => ("No secrets".into(), c.muted_foreground),
        (Some(n), None) => (secrets(n), c.muted_foreground),
    };
    Some(rows::detail(words, ink))
}

fn controls(app: &App, server: &str, card: &Card) -> El {
    let look = app.look();
    let vault = vault(app, server).map(|v| v.state);
    let mut out: Vec<El> = vault.map(|v| lock_state(app, v)).into_iter().collect();
    if card.mode == Mode::Reset {
        let (keep, go) = (server.to_string(), server.to_string());
        out.push(keep_or_confirm(
            app,
            "Reset vault?",
            "Reset",
            keep_key(server, None),
            card.busy,
            move |app, tx| state::open(app, &keep, Mode::Idle, tx),
            move |app, _| state::reset(app, &go),
        ));
        return apart(out);
    }
    let small = |key: &str| Button::new(format!("vault/{server}/{key}")).size(Size::Sm);
    let to = server.to_string();
    if !card.values.is_empty() {
        let cancel = small("cancel").label("Cancel").variant(Variant::Ghost).muted();
        out.push(
            cancel
                .build(look)
                .on_press(move |app: &mut App, tx: &mut Tx| state::open(app, &to, Mode::Idle, tx)),
        );
    } else if vault == Some(VaultState::Locked) {
        let unlock = small("unlock").label("Unlock").icon(&LOCK_OPEN);
        let unlock = unlock.variant(Variant::Outline).disabled(card.busy);
        out.push(
            unlock
                .build(look)
                .on_press(move |app: &mut App, tx: &mut Tx| state::unlock(app, &to, tx)),
        );
    } else if vault == Some(VaultState::NoPassphrase) {
        let set = small("set").label("Set passphrase").variant(Variant::Outline);
        out.push(
            set.build(look)
                .on_press(move |app: &mut App, tx: &mut Tx| state::open(app, &to, Mode::Set, tx)),
        );
    }
    let count = card.secrets.as_ref().map_or(0, Vec::len);
    out.push(more(
        app,
        format!("{VAULT_MENU}{server}"),
        format!("{} options", machine_name(app, server)),
        can(app, server, count) == (false, false),
    ));
    apart(out)
}

/// The dots that open menu `id`. The button is keyed after it.
fn more(app: &App, id: String, name: String, disabled: bool) -> El {
    let trigger = format!("{id}/more");
    let button = Button::new(&trigger)
        .name(name)
        .icon(&lucide::ELLIPSIS)
        .variant(Variant::Ghost)
        .size(Size::IconSm)
        .menu_open(app.menu(&id).is_some())
        .disabled(disabled);
    rows::opens_menu(button.build(app.look()), &id, trigger)
}

/// The vault's state as a glyph: open, shut, or a dashed lock for a vault with
/// no passphrase yet.
fn lock_state(app: &App, state: VaultState) -> El {
    let c = &app.look().c;
    let (glyph, ink) = match state {
        VaultState::Open => (&LOCK_OPEN, c.muted_foreground),
        VaultState::Locked => (&LOCK, c.foreground),
        VaultState::NoPassphrase => (&LOCK_DASHED, fade(c.muted_foreground, 0.5)),
    };
    row()
        .key("lock")
        .role("image")
        .label(lock_tip(state))
        .size(28.0, 28.0)
        .center()
        .help(lock_tip(state))
        .child(icon(glyph, 16.0).color(ink))
}

/// One inline passphrase row: the first field carries the lock, the verb sits
/// at the end.
fn form(app: &App, server: &str, card: &Card) -> El {
    let look = app.look();
    let labels = card.mode.fields();
    let last = labels.len() - 1;
    let fields = card.values.iter().zip(labels).enumerate().map(|(i, (value, label))| {
        let shown = FieldState {
            invalid: i == last && last > 0 && card.differs(),
            busy: card.busy,
            ..FieldState::default()
        };
        let (at, to) = (server.to_string(), server.to_string());
        let key = format!("vault/{server}/value{i}");
        rows::secret_field(look, &key, value, label, label, i == 0, shown, move |e| {
            e.on_secret_edit_opt(move |app: &mut App| {
                let card = app.part_mut::<State>().cards.get_mut(&at)?;
                card.values.get_mut(i)
            })
            .on_submit(move |app: &mut App, _: &mut Tx| state::submit(app, &to))
        })
    });
    let to = server.to_string();
    let verb = match card.mode {
        Mode::Unlock => "Unlock",
        Mode::Set => "Set",
        _ => "Save",
    };
    let mut send = Button::new(format!("vault/{server}/send"))
        .label(verb)
        .disabled(card.busy || !card.ready() || state::wait_left(app, server, card.mode) > 0);
    if card.mode == Mode::Unlock {
        send = send.icon(&LOCK_OPEN);
    }
    let keys: Vec<String> = (0..labels.len()).map(|i| value_key(server, i)).collect();
    let of = keys.clone();
    let send = send.build(look).on_press(move |app: &mut App, tx: &mut Tx| {
        keep_caret(app, &of, tx);
        state::submit(app, &to);
    });
    let form = row().w_full().items_center().gap(8.0).children(fields).child(send);
    secret_form(app, form, &keys)
}

/// A question asked in the row itself: Keep, then the destructive verb.
fn keep_or_confirm(
    app: &App,
    question: &str,
    verb: &str,
    keep: String,
    busy: bool,
    on_keep: impl Fn(&mut App, &mut Tx) + 'static,
    on_confirm: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let look = app.look();
    let confirm = Button::new(format!("{keep}/{verb}"))
        .label(verb)
        .icon(&lucide::TRASH2)
        .variant(Variant::Destructive)
        .size(Size::Sm)
        .disabled(busy);
    let keep = Button::new(keep).label("Keep").variant(Variant::Ghost).size(Size::Sm);
    row()
        .items_center()
        .gap(8.0)
        .child(text(question).font(type_::UI).color(look.c.muted_foreground))
        .child(keep.build(look).on_press(on_keep))
        .child(confirm.build(look).on_press(on_confirm))
}

fn secret_row(app: &App, card: &Card, server: &str, secret: &Secret, locked: bool) -> El {
    let look = app.look();
    let c = &look.c;
    let name = &secret.name;
    let row = card.rows.get(name).cloned().unwrap_or_default();
    let line = match &row.error {
        Some(error) => rows::detail(error, c.destructive),
        None => {
            let ink = if locked {
                fade(c.muted_foreground, 0.7)
            } else {
                c.muted_foreground
            };
            rows::detail(format!("Saved {}", when(&secret.modified)), ink)
        }
    };
    let mut out = Vec::new();
    // A locked vault still lists its names, with nothing to do to them.
    if !locked && row.deleting {
        let (at, to) = (server.to_string(), server.to_string());
        let (kept, gone) = (name.clone(), name.clone());
        out.push(keep_or_confirm(
            app,
            "Delete secret?",
            "Delete",
            keep_key(server, Some(name)),
            row.busy,
            move |app, tx| state::ask_delete(app, &at, &kept, false, tx),
            move |app, _| state::delete(app, &to, &gone),
        ));
    } else if !locked {
        let (to, of, on) = (server.to_string(), name.clone(), !secret.always);
        let key = format!("vault/{server}/{name}/auto");
        let auto = IconToggle::new(key, &dray::NEW_BOT, "Agents use it without asking", secret.always);
        out.push(
            auto.small()
                .build(look)
                .on_press(move |app: &mut App, _: &mut Tx| state::set_auto(app, &to, &of, on)),
        );
        out.push(more(
            app,
            format!("{SECRET_MENU}{server}/{name}"),
            format!("{name} options"),
            false,
        ));
    }
    let mut row = CardRow::new(name.as_str()).detail(line).dim(locked);
    // An empty box would still take the gap before it from a long name.
    if !out.is_empty() {
        row = row.child(apart(out));
    }
    row.build(look)
        .key(format!("vault/{server}/{name}"))
        // 48 and the title's own 4 put the name under the machine's.
        .pl(48.0)
}

/// Closes a vault's menu once it has nothing left to offer. Its button stays, so
/// the menu would otherwise come back by itself with the first entry that does.
pub fn close_spent_menu(app: &mut App) -> bool {
    let spent = app
        .menu
        .as_ref()
        .and_then(|open| open.id.strip_prefix(VAULT_MENU))
        .is_some_and(|server| {
            let cards = app.part::<State>().map(|s| &s.cards);
            let count = cards.and_then(|c| c.get(server)?.secrets.as_ref()).map_or(0, Vec::len);
            can(app, server, count) == (false, false)
        });
    if spent {
        app.menu = None;
    }
    spent
}

/// Draws whichever of the cards' menus is open.
pub fn float_menu(app: &App, state: &State) {
    let Some(open) = app.menu.as_ref() else { return };
    let c = &app.look().c;
    let small = |label: &str, i| Item::new(label).lead(icon(i, 14.0).color(app.look().var("--popover-foreground")));
    let danger = |label: &str| {
        let bin = icon(&lucide::TRASH2, 14.0).color(c.destructive);
        Item::new(label).lead(bin).danger()
    };
    let mut entries: Vec<Entry<App>> = Vec::new();
    let width;
    if let Some(server) = open.id.strip_prefix(VAULT_MENU) {
        if !reachable(app).any(|s| s == server) {
            return;
        }
        let count = state
            .cards
            .get(server)
            .and_then(|c| c.secrets.as_ref())
            .map_or(0, Vec::len);
        let (can_lock, can_reset) = can(app, server, count);
        width = 224.0;
        if can_lock {
            let (change, lock) = (server.to_string(), server.to_string());
            entries.push(
                small("Change passphrase", &hero::KEY)
                    .on_select(move |app: &mut App, tx: &mut Tx| state::open(app, &change, Mode::Change, tx))
                    .into(),
            );
            entries.push(
                small("Lock", &LOCK)
                    .on_select(move |app: &mut App, _: &mut Tx| state::lock(app, &lock))
                    .into(),
            );
        }
        if can_reset {
            let reset = server.to_string();
            entries.push(
                danger("Reset vault")
                    .on_select(move |app: &mut App, tx: &mut Tx| state::open(app, &reset, Mode::Reset, tx))
                    .into(),
            );
        }
    } else if let Some((server, name)) = open.id.strip_prefix(SECRET_MENU).and_then(|id| id.rsplit_once('/')) {
        let listed = state.cards.get(server).and_then(|c| c.secrets.as_ref());
        let Some(secret) = listed.into_iter().flatten().find(|s| s.name == name).cloned() else {
            return;
        };
        width = 176.0;
        let (to, of) = (server.to_string(), name.to_string());
        let on = server.to_string();
        entries.push(
            small("Replace", &lucide::REFRESH_CW)
                .on_select(move |app: &mut App, _: &mut Tx| state::open_dialog(app, Some(&on), Some(secret.clone())))
                .into(),
        );
        entries.push(
            danger("Delete")
                .on_select(move |app: &mut App, tx: &mut Tx| state::ask_delete(app, &to, &of, true, tx))
                .into(),
        );
    } else {
        return;
    }
    if entries.is_empty() {
        return;
    }
    let menu = Menu::new(open.id.clone(), open.at.clone(), entries)
        .width(width)
        .align_end();
    app.float(|layer| menu.build(app.look(), layer, |app: &mut App, _| app.menu = None));
}

/// The day of `stamp` in the reader's own zone. Empty where it doesn't parse.
fn when(stamp: &str) -> String {
    DateTime::parse_from_rfc3339(stamp)
        .map_or_else(|_| String::new(), |t| time::dated(t.with_timezone(&Local).date_naive()))
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    #[test]
    fn a_stamp_reads_as_its_day_and_year() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 2).unwrap();
        assert_eq!(when("2026-11-02T12:00:00Z"), time::dated(day));
        assert_eq!(when("soon"), "");
        assert_eq!(when(""), "");
    }

    #[test]
    fn one_secret_is_not_secrets() {
        assert_eq!(secrets(1), "1 secret");
        assert_eq!(secrets(3), "3 secrets");
    }
}
