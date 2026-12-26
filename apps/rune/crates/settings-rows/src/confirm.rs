use rune::{El, Tx, row};
use ui_base::App;
use ui_base::icons::lucide;
use ui_base::kit::{Button, Look, Size, Variant};

/// A settings row's question, asked in place: Cancel, then the verb. Cancel
/// leads so Enter pressed twice out of habit changes nothing.
pub struct CancelOrConfirm {
    key: String,
    verb: String,
    destructive: bool,
    busy: bool,
    gap: f32,
    muted: bool,
    wrap: bool,
    ahead: Vec<El>,
}

impl CancelOrConfirm {
    pub fn new(key: impl Into<String>, verb: impl Into<String>) -> CancelOrConfirm {
        CancelOrConfirm {
            key: key.into(),
            verb: verb.into(),
            destructive: true,
            busy: false,
            gap: 6.0,
            muted: false,
            wrap: false,
            ahead: Vec::new(),
        }
    }

    /// For a switch that loses nothing, where red would say it does.
    pub fn harmless(mut self) -> Self {
        self.destructive = false;
        self
    }

    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Between the question and its answers, where a row sets them closer than 6.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Among the quiet lines under a row, whose ink Cancel takes.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// Takes more lines where one is too narrow for it.
    pub fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }

    /// Drawn ahead of the pair, for a row that names its question.
    pub fn child(mut self, e: El) -> Self {
        self.ahead.push(e);
        self
    }

    /// Puts the focus on Cancel, from the press that asks the question: it
    /// takes the focus the leaving button drops, so a keyboard stays put.
    pub fn focus(tx: &mut Tx, key: &str) {
        let ring = tx.focus_visible();
        tx.focus_when_shown(format!("{key}/cancel"), ring);
    }

    pub fn build(
        self,
        look: &Look,
        confirm: impl Fn(&mut App, &mut Tx) + 'static,
        cancel: impl Fn(&mut App, &mut Tx) + 'static,
    ) -> El {
        let keep = Button::new(format!("{}/cancel", self.key))
            .label("Cancel")
            .variant(Variant::Ghost)
            .size(Size::Sm);
        let keep = if self.muted { keep.muted() } else { keep };
        let keep = keep.build(look).on_press(cancel);
        let act = Button::new(format!("{}/confirm", self.key))
            .label(self.verb)
            .variant(if self.destructive {
                Variant::Destructive
            } else {
                Variant::Outline
            })
            .size(Size::Sm)
            .disabled(self.busy)
            .build(look);
        // Not left to `disabled` alone: a second press must not send the write twice.
        let act = if self.busy { act } else { act.on_press(confirm) };
        let ask = row()
            .key(self.key)
            .items_center()
            .gap(self.gap)
            .children(self.ahead)
            .child(keep)
            .child(act);
        if self.wrap { ask.flex_wrap().justify_end() } else { ask }
    }
}

/// A list row's question, asked in place: Confirm, then an X to keep the row.
/// Two controls where two sat before, so nothing shoves its name sideways.
pub struct ConfirmOrKeep {
    key: String,
    confirm: String,
    keep: String,
    small: bool,
}

impl ConfirmOrKeep {
    /// Both labels are spoken names, since the pair sits on a row among others like it.
    pub fn new(key: impl Into<String>, confirm: impl Into<String>, keep: impl Into<String>) -> ConfirmOrKeep {
        ConfirmOrKeep {
            key: key.into(),
            confirm: confirm.into(),
            keep: keep.into(),
            small: false,
        }
    }

    /// A size up, beside 28px controls.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn build(
        self,
        look: &Look,
        confirm: impl Fn(&mut App, &mut Tx) + 'static,
        keep: impl Fn(&mut App, &mut Tx) + 'static,
    ) -> El {
        let (size, square) = if self.small {
            (Size::Sm, Size::IconSm)
        } else {
            (Size::Xs, Size::IconXs)
        };
        let act = Button::new(format!("{}/confirm", self.key))
            .label("Confirm")
            .name(self.confirm)
            .variant(Variant::Destructive)
            .size(size)
            .build(look)
            .on_press(confirm);
        let cross = Button::new(format!("{}/keep", self.key))
            .name(self.keep)
            .icon(&lucide::X)
            .variant(Variant::Ghost)
            .size(square)
            .muted()
            .build(look)
            .on_press(keep);
        row().key(self.key).items_center().gap(4.0).child(act).child(cross)
    }
}

#[cfg(test)]
mod tests {
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

    use super::*;

    #[derive(Default)]
    struct Test {
        asking: bool,
        busy: bool,
        done: u32,
    }

    fn view(app: &App, cx: &mut Cx<App>) -> El {
        // As the app's own view sets them.
        cx.web_focus();
        cx.no_focus_rescue();
        let look = app.look();
        let test = app.part::<Test>().unwrap();
        if !test.asking {
            return Button::new("remove")
                .label("Remove")
                .build(look)
                .on_press(|app: &mut App, tx: &mut Tx| {
                    app.part_mut::<Test>().asking = true;
                    CancelOrConfirm::focus(tx, "ask");
                });
        }
        rune::col().child(CancelOrConfirm::new("ask", "Remove").busy(test.busy).build(
            look,
            |app, _| app.part_mut::<Test>().done += 1,
            |app, _| app.part_mut::<Test>().asking = false,
        ))
    }

    fn start() -> Runtime<App> {
        let mut app = App::bare();
        app.part_mut::<Test>();
        let mut rt = Runtime::new(app, view, (400.0, 100.0), Env::new(true, 1.0));
        press(&mut rt, Key::Tab);
        rt
    }

    fn press(rt: &mut Runtime<App>, key: Key) {
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
    }

    fn state(rt: &Runtime<App>) -> (bool, u32) {
        let test = rt.state.part::<Test>().unwrap();
        (test.asking, test.done)
    }

    #[test]
    fn enter_pressed_twice_asks_and_takes_it_back() {
        let mut rt = start();
        press(&mut rt, Key::Enter);
        assert_eq!(state(&rt), (true, 0));
        press(&mut rt, Key::Enter);
        assert_eq!(state(&rt), (false, 0));
    }

    #[test]
    fn the_verb_is_one_tab_on_and_a_busy_one_does_nothing() {
        let mut rt = start();
        press(&mut rt, Key::Enter);
        press(&mut rt, Key::Tab);
        press(&mut rt, Key::Enter);
        assert_eq!(state(&rt), (true, 1));
        rt.update(|app, _| app.part_mut::<Test>().busy = true);
        press(&mut rt, Key::Enter);
        assert_eq!(state(&rt), (true, 1));
        rt.frame(1.0 / 60.0);
        let x = 90.0; // On the verb: Cancel is 62 wide.
        rt.pointer_move(x, 14.0);
        rt.pointer_down(x, 14.0);
        rt.pointer_up(x, 14.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(state(&rt), (true, 1));
        rt.update(|app, _| app.part_mut::<Test>().busy = false);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, 14.0);
        rt.pointer_up(x, 14.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(state(&rt), (true, 2));
    }
}
