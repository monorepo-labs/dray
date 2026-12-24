//! One pull request: a row that says what it is and how big it is, opening
//! onto whether it can land, what the checks say and what was left on it.

use rune::{Cursor, El, Tx, col, icon, row, text};
use ui_base::icons::lucide;
use ui_base::kit::{Button, Size, Variant};
use ui_base::store::time::relative;
use ui_base::{App, faces, fade, kit, radius, type_};

use ui_prs::{
    PrAction, PrCheck, PullRequest, ReviewerState, merge_button, merge_readiness, merge_request_project,
    strip_bot_markers, summarize_checks, tone_ink,
};

use crate::state::{self, Panel, Row, Seat};
use crate::{Pane, marks, sentence};

/// A small button's sides: its 10px, and the clear 1px border React's has.
pub(crate) const SM_PAD: f32 = 11.0;

/// Changes a row's own state, from a press inside it.
fn on_row(seat: Seat, url: &str, f: impl Fn(&mut Row) + 'static) -> impl Fn(&mut App, &mut Tx) + 'static {
    let url = url.to_string();
    move |app: &mut App, _: &mut Tx| {
        if let Some(row) = app.part_mut::<Panel>().row_mut(seat, &url) {
            f(row);
        }
    }
}

/// Opens `url` in the system's browser, as every link on a pull request's rows does.
fn open(url: &str) -> impl Fn(&mut App, &mut Tx) + 'static {
    let url = url.to_string();
    move |_: &mut App, tx: &mut Tx| {
        if let Err(e) = tx.open_url(&url) {
            log::warn!("could not open a link: {e:?}");
        }
    }
}

impl Pane<'_> {
    pub(crate) fn request(&self, pr: &PullRequest, collapsible: bool, last: bool) -> El {
        let c = &self.look.c;
        let fresh = Row::default();
        let state = self.state.rows.get(&pr.url).unwrap_or(&fresh);
        let open = !collapsible || !state.collapsed;
        let body = open.then(|| {
            // A merged one has no base worth naming, and its header carries the
            // merge glyph: a line saying "Merged" would repeat it.
            let readiness = (!(pr.state == "MERGED")).then(|| self.readiness(pr));
            let cleanup = (!(pr.state == "OPEN") && pr.head_ref_exists && !pr.is_cross_repository)
                .then(|| self.cleanup(pr, state));
            col()
                .w_full()
                .gap(16.0)
                .pb(12.0)
                .children(self.page().then(|| self.description(pr)))
                .children(readiness)
                .children(cleanup)
                .child(self.checks(pr))
                .child(self.comments(pr, state))
        });
        col()
            .key(self.key(&pr.url, "request"))
            .w_full()
            .border_sides([0.0, 0.0, if last { 0.0 } else { 1.0 }, 0.0], c.border)
            .border_layout()
            .child(self.header(pr, collapsible, open))
            .children(body)
    }

    fn header(&self, pr: &PullRequest, collapsible: bool, open_now: bool) -> El {
        let c = &self.look.c;
        let ink = self.look.var("--sidebar-foreground");
        let title = text(pr.title.clone()).font(type_::UI).color(ink).grow(1.0).min_w(0.0);
        // Whole on the page, where a cut title is what the reader came to read.
        let title = if self.page() {
            title.wrap().max_lines(3)
        } else {
            title.truncate()
        };
        let forge = if merge_request_project(&pr.url).is_some() {
            "GitLab"
        } else {
            "GitHub"
        };
        let name = format!("Open on {forge}");
        let link = row()
            .key(self.key(&pr.url, "link"))
            .role("button")
            .label(name.clone())
            .help(name)
            .size(24.0, 24.0)
            .mr(-4.0)
            .center()
            .radius(radius::MD)
            .cursor(Cursor::Pointer)
            .hover_fill(if self.look.dark {
                fade(c.muted, 0.5)
            } else {
                self.look.fill_ghost()
            })
            .hover_group()
            .press_offset(0.0, 1.0)
            .child(
                icon(&lucide::EXTERNAL_LINK, 12.0)
                    .color(self.faint())
                    .group_color(c.muted_foreground),
            );
        let line = row()
            .key(self.key(&pr.url, "header"))
            .w_full()
            .items_center()
            .gap(8.0)
            .px(12.0)
            .py(10.0)
            .children(collapsible.then(|| chevron(14.0, c.muted_foreground, open_now)))
            .child(marks::state_icon(self.look, pr))
            .child(
                text(format!("#{}", pr.number))
                    .font(type_::UI)
                    .color(c.muted_foreground),
            )
            .child(title)
            .child(ui_prs::counts(self.look, pr.additions, pr.deletions))
            .child(kit::focus_ring(self.look, link).on_press(open(&pr.url)));
        if !collapsible {
            return line;
        }
        let (seat, url) = (self.seat, pr.url.clone());
        line.role("button")
            .label(format!("#{} {}", pr.number, pr.title))
            .expanded(open_now)
            .cursor(Cursor::Pointer)
            .hover_fill(fade(self.look.var("--sidebar-accent"), 0.5))
            .focus_ring(2.0, 0.0, self.look.var("--sidebar-ring"))
            .on_press(move |app: &mut App, _: &mut Tx| state::toggle(app, seat, &url))
    }

    /// Who opened it and where it goes, its labels and reviewers, then its own words.
    fn description(&self, pr: &PullRequest) -> El {
        let c = &self.look.c;
        let read = ui_prs::picked_detail(self.app);
        let detail = read.detail;
        let line = |s: String| text(s).font(type_::UI).color(c.muted_foreground);
        let ago = |at: &str| relative(at, self.app.now);

        let author = if pr.author.is_empty() { "Someone" } else { &pr.author };
        let since = detail.filter(|d| !d.created_at.is_empty()).map(|d| ago(&d.created_at));
        let mut opened = format!("{author} opened this");
        if let Some(since) = since {
            opened = format!("{opened} {since}");
        }
        let face = if pr.author.is_empty() { "?" } else { &pr.author };
        let files = if pr.changed_files == 1 { "file" } else { "files" };
        let facts = row()
            .w_full()
            .flex_wrap()
            .items_center()
            .gaps(6.0, 12.0)
            .child(marks::state_word(self.look, pr))
            .child(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(faces::person(self.look, face, 16.0))
                    .child(line(opened)),
            )
            .child(line(format!("{} {files}", pr.changed_files)))
            .children((!pr.updated_at.is_empty()).then(|| line(format!("Updated {}", ago(&pr.updated_at)))));

        let code = |name: &str| {
            row()
                .px(4.0)
                .radius(4.0)
                .fill(c.muted)
                .child(text(name).font(type_::CODE).color(c.foreground).truncate())
        };
        // Base first, as GitHub writes it: the head merges into it.
        let branches = row()
            .w_full()
            .items_center()
            .gap(6.0)
            .child(icon(&lucide::GIT_BRANCH, 14.0).color(c.muted_foreground))
            .child(code(&pr.base_ref_name))
            .child(line("←".into()).label("from"))
            .child(code(&pr.head_ref_name).min_w(0.0).shrink());

        let labels = detail.filter(|d| !d.labels.is_empty()).map(|d| {
            let chips = d.labels.iter().map(|l| marks::label_chip(self.look, &l.name, &l.color));
            row().w_full().flex_wrap().gap(4.0).children(chips)
        });
        let reviewers = detail.filter(|d| !d.reviewers.is_empty()).map(|d| {
            let people = d.reviewers.iter().map(|r| {
                let (word, ink) = match r.state {
                    ReviewerState::Requested => ("awaiting review", c.accent_command),
                    ReviewerState::Approved => ("approved", c.accent_add),
                    ReviewerState::ChangesRequested => ("requested changes", c.destructive),
                    ReviewerState::Commented | ReviewerState::Other => ("commented", c.muted_foreground),
                };
                row()
                    .items_center()
                    .gap(6.0)
                    .child(faces::person(self.look, &r.name, 16.0))
                    .child(line(r.name.clone()).color(c.foreground))
                    .child(line(word.into()).color(ink))
            });
            row()
                .w_full()
                .flex_wrap()
                .items_center()
                .gaps(6.0, 12.0)
                .children(people)
        });
        let body = detail.map(|d| strip_bot_markers(&d.body));
        let words = match (body, read.error) {
            (Some(body), _) if body.is_empty() => Some(line("No description.".into())),
            (Some(body), _) => Some(self.markdown(self.key(&pr.url, "body"), &body)),
            (None, Some(e)) => {
                let said = match sentence(e) {
                    "" => "Could not read the description.",
                    said => said,
                };
                Some(line(said.into()).color(c.destructive).wrap())
            }
            (None, None) => read.loading.then(|| line("Reading the description…".into())),
        };
        col()
            .w_full()
            .gap(12.0)
            .px(12.0)
            .child(facts)
            .child(branches)
            .children(labels)
            .children(reviewers)
            .children(words)
    }

    /// Whether it can land, where it lands and the button that lands it, on one row.
    fn readiness(&self, pr: &PullRequest) -> El {
        let c = &self.look.c;
        let readiness = merge_readiness(pr);
        let into = ((pr.state == "OPEN") && !self.page()).then(|| {
            let lead = "into ";
            let span = rune::Span::new(0, lead.len()).color(fade(c.muted_foreground, 0.5));
            rune::rich(format!("{lead}{}", pr.base_ref_name), vec![span])
                .font(type_::UI)
                .color(c.muted_foreground)
                .truncate()
                .min_w(0.0)
                .grow(1.0)
        });
        let buttons = match pr.state.as_str() {
            "CLOSED" => vec![self.write(pr, "reopen", PrAction::Reopen, "Reopen")],
            "OPEN" if pr.is_draft => vec![self.write(pr, "ready", PrAction::Ready, "Ready for review")],
            "OPEN" => vec![self.merge(pr)],
            _ => Vec::new(),
        };
        let line = row()
            .w_full()
            .min_h(28.0)
            .items_center()
            .gap(8.0)
            .child(
                text(readiness.label)
                    .font(type_::medium(type_::UI))
                    .color(tone_ink(self.look, readiness.tone)),
            )
            // It fills the row itself: a spacer after it would cost it a gap.
            .child(into.unwrap_or_else(kit::grow))
            .child(row().items_center().gap(6.0).children(buttons));
        let why = readiness
            .detail
            .map(|why| text(why).font(type_::UI).color(c.muted_foreground).mt(2.0).wrap());
        col().w_full().px(12.0).child(line).children(why)
    }

    /// A button for a write that asks nothing first.
    fn write(&self, pr: &PullRequest, key: &str, act: PrAction, label: &str) -> El {
        let (seat, number) = (self.seat, pr.number);
        self.outline(pr, key, act, label)
            .on_press(move |app: &mut App, tx: &mut Tx| state::act(app, seat, number, act, tx))
    }

    fn outline(&self, pr: &PullRequest, key: &str, act: PrAction, label: &str) -> El {
        let doing = self.read.acting.is_some_and(|a| a.is(pr.number, act));
        let button = Button::new(self.key(&pr.url, key))
            .variant(Variant::Outline)
            .size(Size::Sm)
            .busy(self.read.acting.is_some())
            .label(if doing { act.busy_label() } else { label });
        let button = if doing {
            button.leading(kit::spinner(16.0, self.look.c.foreground))
        } else {
            button
        };
        button.build(self.look).px(SM_PAD)
    }

    fn cancel(&self, pr: &PullRequest, key: &str, back: impl Fn(&mut Row) + 'static) -> El {
        Button::new(self.key(&pr.url, key))
            .variant(Variant::Ghost)
            .size(Size::Sm)
            .label("Cancel")
            .build(self.look)
            .px(SM_PAD)
            .on_press(on_row(self.seat, &pr.url, back))
    }

    fn merge(&self, pr: &PullRequest) -> El {
        let (seat, number) = (self.seat, pr.number);
        let key = state::merge_key(seat, &pr.url);
        merge_button(self.app, &key, pr, self.read.acting, move |app, method, tx| {
            state::act(app, seat, number, PrAction::Merge(method), tx);
        })
    }

    /// The head branch still on the remote, and the button that removes it.
    fn cleanup(&self, pr: &PullRequest, state: &Row) -> El {
        let c = &self.look.c;
        let lead = "branch ";
        let span = rune::Span::new(0, lead.len()).color(fade(c.muted_foreground, 0.5));
        let name = rune::rich(format!("{lead}{}", pr.head_ref_name), vec![span])
            .font(type_::UI)
            .color(c.muted_foreground)
            .truncate()
            .min_w(0.0)
            .grow(1.0)
            .help(pr.head_ref_name.clone());
        let (seat, number, url) = (self.seat, pr.number, pr.url.clone());
        let buttons = if state.deleting {
            let sure = Button::new(self.key(&pr.url, "confirm-delete"))
                .variant(Variant::Destructive)
                .size(Size::Sm)
                .busy(self.read.acting.is_some())
                .label("Delete branch")
                .build(self.look)
                .px(SM_PAD)
                .on_press(move |app: &mut App, tx: &mut Tx| {
                    if let Some(row) = app.part_mut::<Panel>().row_mut(seat, &url) {
                        row.deleting = false;
                    }
                    state::act(app, seat, number, PrAction::DeleteBranch, tx);
                });
            vec![self.cancel(pr, "cancel-delete", |row| row.deleting = false), sure]
        } else {
            let ask = self.outline(pr, "delete", PrAction::DeleteBranch, "Delete branch");
            vec![ask.on_press(on_row(seat, &pr.url, |row| row.deleting = true))]
        };
        row()
            .w_full()
            .min_h(28.0)
            .items_center()
            .gap(8.0)
            .px(12.0)
            .child(name)
            .child(row().items_center().gap(6.0).children(buttons))
    }

    /// A heading, its count and what sits at its far end.
    pub(crate) fn section(&self, title: &str, count: String, action: Vec<El>) -> El {
        let c = &self.look.c;
        let ink = self.look.var("--sidebar-foreground");
        row()
            .w_full()
            .items_baseline()
            .gap(8.0)
            .px(12.0)
            .pb(4.0)
            .child(text(title).font(type_::UI).color(ink))
            .children((!count.is_empty()).then(|| text(count).font(type_::UI).color(c.muted_foreground)))
            .child(kit::grow())
            .children(action)
    }

    /// The one line a section draws when it holds nothing.
    pub(crate) fn nothing(&self, note: &str) -> El {
        let line = text(note).font(type_::UI).color(self.look.c.muted_foreground);
        row().px(12.0).py(4.0).child(line)
    }

    fn checks(&self, pr: &PullRequest) -> El {
        let head = self.section("Checks", counted(&pr.checks), Vec::new());
        let list = col().w_full().child(head);
        if pr.checks.is_empty() {
            return list.child(self.nothing("No checks on this branch."));
        }
        let check = |(i, check): (usize, &PrCheck)| {
            let c = &self.look.c;
            let ink = self.look.var("--sidebar-foreground");
            let line = row()
                .key(self.key(&pr.url, &format!("check/{}-{i}", check.name)))
                .w_full()
                .items_center()
                .gap(8.0)
                .px(12.0)
                .py(4.0)
                .child(marks::check_icon(self.look, check.state))
                .child(faces::person(self.look, &check.name, 16.0))
                .child(text(check.name.clone()).font(type_::UI).color(ink).truncate())
                .children(
                    check
                        .workflow
                        .as_ref()
                        .map(|workflow| text(workflow.clone()).font(type_::UI).color(c.muted_foreground)),
                );
            // The whole row opens the log: one fact, one destination.
            match &check.url {
                Some(url) => kit::focus_ring(self.look, line)
                    .role("button")
                    .label(
                        check
                            .workflow
                            .iter()
                            .fold(check.name.clone(), |name, w| format!("{name} {w}")),
                    )
                    .cursor(Cursor::Pointer)
                    .on_press(open(url)),
                None => line,
            }
        };
        list.children(pr.checks.iter().enumerate().map(check))
    }

    /// Somebody else's words: their paths are another checkout's, so none is a link.
    pub(crate) fn markdown(&self, key: String, body: &str) -> El {
        ui_markdown::markdown::Markdown::new(body)
            .key(key)
            .selectable(true)
            .on_link_tx(|app: &mut App, url, tx| {
                if url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:") {
                    app.act(ui_base::Action::OpenUrl(url.into()), tx);
                }
            })
            .render(&ui_markdown::style(self.look))
    }
}

/// `2 failing · 1 running · 9 passed`. Nothing for the skipped and cancelled.
fn counted(checks: &[PrCheck]) -> String {
    let sum = summarize_checks(checks);
    let parts = [
        (sum.failed, "failing"),
        (sum.pending, "running"),
        (sum.passed, "passed"),
    ];
    let said = parts.iter().filter(|(n, _)| *n > 0);
    said.map(|(n, word)| format!("{n} {word}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A disclosure's arrow, turned down while it is open.
pub(crate) fn chevron(size: f32, ink: rune::Color, open: bool) -> El {
    icon(&lucide::CHEVRON_RIGHT, size)
        .color(ink)
        .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })
}
