use rune::{El, Tx, col, row};
use ui_base::App;
use ui_base::kit::Look;

use crate::card::ROW;
use crate::{IconTile, Mark, Words};

type Press = Box<dyn Fn(&mut App, &mut Tx)>;

/// One setting in a card: the icon on its tile, the label with a line under
/// it, and the control at the far end, centred on the pair.
pub struct SettingRow {
    id: String,
    label: String,
    icon: Option<Mark>,
    description: Option<Words>,
    stacked: bool,
    dim: bool,
    trailing: Option<El>,
    control: Vec<El>,
    press: Option<Press>,
}

impl SettingRow {
    /// `id` keys the label, for the control to name with `.labelled_by(id)`.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> SettingRow {
        SettingRow {
            id: id.into(),
            label: label.into(),
            icon: None,
            description: None,
            stacked: false,
            dim: false,
            trailing: None,
            control: Vec::new(),
            press: None,
        }
    }

    pub fn icon(mut self, icon: impl Into<Mark>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// For state, not explanation: a version, an account, and above all why a
    /// control is disabled. What a setting is for goes in the page's notes.
    pub fn description(mut self, words: impl Into<Words>) -> Self {
        self.description = Some(words.into());
        self
    }

    /// Puts the control under the label at full width: pictures to pick between.
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }

    /// Off or unavailable: the label steps back.
    pub fn dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }

    /// A hint about the control, such as the chord that drives it, just before it.
    pub fn trailing(mut self, hint: El) -> Self {
        self.trailing = Some(hint);
        self
    }

    pub fn child(mut self, control: El) -> Self {
        self.control.push(control);
        self
    }

    pub fn children(mut self, control: impl IntoIterator<Item = El>) -> Self {
        self.control.extend(control);
        self
    }

    /// What pressing the label does: the control's own press, as `<label for>`
    /// has it. Left off for a control that is several elements.
    pub fn on_label(mut self, press: impl Fn(&mut App, &mut Tx) + 'static) -> Self {
        self.press = Some(Box::new(press));
        self
    }

    pub fn build(self, look: &Look) -> El {
        let c = &look.c;
        let ink = if self.dim { c.muted_foreground } else { c.foreground };
        let mut label = Words::Text(self.label).title(ink).key(self.id).w_full();
        if let Some(press) = self.press {
            label = label
                .on_press(move |app: &mut App, tx: &mut Tx| press(app, tx))
                .role("label")
                .focusable(false);
        }
        let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(label);
        if let Some(d) = self.description {
            words = words.child(d.detail(look));
        }
        if self.icon.is_none() {
            words = words.pl(4.0);
        }
        let tile = self.icon.map(|i| IconTile::new(i).dim(self.dim).build(look));
        if self.stacked {
            let line = row()
                .w_full()
                .min_h(32.0)
                .items_center()
                .gap(12.0)
                .children(tile)
                .child(words)
                .children(self.trailing);
            return col().w_full().padding(8.0).gap(8.0).child(line).children(self.control);
        }
        let mut e = row()
            .w_full()
            .min_h(ROW)
            .padding(8.0)
            .gap(12.0)
            .items_center()
            .children(tile)
            .child(words);
        if self.trailing.is_some() || !self.control.is_empty() {
            e = e.child(
                row()
                    .items_center()
                    .gap(12.0)
                    .children(self.trailing)
                    .children(self.control),
            );
        }
        e
    }
}
