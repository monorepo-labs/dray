//! No CLI, or one that is logged out: the one place the app says what `gh` is
//! for. The command is copied and never run, since running an install is the
//! reader's to decide.

use rune::{Cursor, El, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant};
use ui_base::{App, fade, kit, radius, type_};

use ui_open_with::{TERMINAL_OPENER, open_in_button};
use ui_prs::{CliOs, GH_LINUX_PAGE, LOCAL, PrUnavailable, cli_fix_command, cli_os_of, server_of_path};

use crate::request::SM_PAD;
use crate::{Pane, quiet, state};

/// The system Dray runs on, for the command that installs a CLI here.
const HERE: CliOs = if cfg!(target_os = "macos") {
    CliOs::Mac
} else if cfg!(windows) {
    CliOs::Windows
} else {
    CliOs::Linux
};

/// `max-w-64`.
const COLUMN: f32 = 256.0;

impl Pane<'_> {
    pub(crate) fn missing(&self, error: &PrUnavailable, cwd: &str) -> El {
        let missing = &self.state.missing;
        let seat = self.seat;
        let server = server_of_path(cwd);
        let local = server == LOCAL;
        let os = if local {
            HERE
        } else {
            cli_os_of(self.app.machines.servers.get(server).map(|s| s.kind))
        };
        let lead = match error {
            PrUnavailable::NoCli => {
                "This branch's pull requests belong here. Dray reads them through GitHub's CLI.".into()
            }
            PrUnavailable::NoGlab => {
                "This branch's merge requests belong here. Dray reads them through GitLab's CLI.".into()
            }
            PrUnavailable::GlabNotAuthenticated(host) if host.is_empty() => {
                "GitLab's CLI is here but not logged in.".into()
            }
            PrUnavailable::GlabNotAuthenticated(host) => {
                format!("GitLab's CLI is here but not logged in to {host}.")
            }
            _ => "GitHub's CLI is here but not logged in.".to_string(),
        };
        let command = cli_fix_command(error, local, os);
        let small = |key| {
            Button::new(self.key("missing", key))
                .variant(Variant::Ghost)
                .size(Size::Sm)
        };
        let guide = command.is_none().then(|| {
            small("guide")
                .icon(&lucide::EXTERNAL_LINK)
                .label("Guide")
                .build(self.look)
                .px(SM_PAD)
                .h(24.0)
                .on_press(|_: &mut App, tx: &mut Tx| drop(tx.open_url(GH_LINUX_PAGE)))
        });
        let terminal = open_in_button(self.app, &self.key("missing", "terminal"), cwd, &TERMINAL_OPENER, None);
        let looking = missing.checking || self.read.loading;
        let recheck = small("recheck")
            .label(if looking { "Looking…" } else { "Recheck" })
            .disabled(looking)
            .build(self.look)
            .px(SM_PAD)
            .h(24.0)
            .on_press(move |app: &mut App, _: &mut Tx| state::recheck(app, seat));
        let still = missing.still.then(|| {
            let cli = match error {
                PrUnavailable::NoGlab | PrUnavailable::GlabNotAuthenticated(_) => "glab",
                _ => "gh",
            };
            let note = self.names("Still no ", cli, " — Dray looks where your login shell looks.");
            quiet(note, COLUMN)
        });
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(12.0)
            .padding(24.0)
            .child(quiet(self.muted(lead), COLUMN))
            .children(command.map(|command| self.cure(command)))
            .child(
                row()
                    .items_center()
                    .gap(6.0)
                    .children(guide)
                    .children(terminal)
                    .child(recheck),
            )
            .children(still)
    }

    /// The command, and a copy button on it.
    fn cure(&self, command: String) -> El {
        let c = &self.look.c;
        let seat = self.seat;
        let glyph = if self.state.missing.copied {
            &lucide::CHECK
        } else {
            &lucide::COPY
        };
        let copy = row()
            .key(self.key("missing", "copy"))
            .role("button")
            .label(format!("Copy {command}"))
            .size(24.0, 24.0)
            .center()
            .radius(radius::SM)
            .cursor(Cursor::Pointer)
            .hover_fill(self.look.var("--sidebar-accent"))
            .hover_group()
            .child(icon(glyph, 14.0).color(c.muted_foreground).group_color(c.foreground));
        let line = text(command.clone()).font(type_::CODE).color(c.foreground);
        let press = move |app: &mut App, tx: &mut Tx| state::copy_cure(app, seat, command.clone(), tx);
        row()
            .items_center()
            .gap(4.0)
            .radius(radius::MD)
            .border(1.0, if self.look.dark { c.input } else { c.border })
            .border_layout()
            .py(4.0)
            .pl(8.0)
            .pr(4.0)
            .child(line)
            .child(kit::focus_ring(self.look, copy).on_press(press))
    }

    /// `text-muted-foreground/60`, taking the full one under the pointer.
    pub(crate) fn faint(&self) -> rune::Color {
        fade(self.look.c.muted_foreground, 0.6)
    }
}
