//! `ListGroup.tsx`'s `RepoMenu` and `PickTarget.tsx`: a control that wears its
//! pick, and the menu it opens. Each draws its trigger, told what opens the menu,
//! and its menu, for while that is open.

use rune::{El, Side, Tx, icon, row, text};
use ui_icons::{dray, lucide};
use ui_theme::{fade, radius, type_};

use crate::{At, Entry, Item, Layer, Look, Menu, css_transition, focus_ring, menu_trigger};

/// Which repository a list is reading, on its face.
pub struct RepoMenu {
    key: String,
    repo: Option<String>,
    repos: Vec<Repo>,
    placeholder: String,
    any: Option<String>,
    heading: String,
    gitlab: bool,
}

/// One repository to pick: `owner/name` for a GitHub one.
#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    pub id: String,
    pub name: String,
}

impl RepoMenu {
    /// `placeholder` is what it says with nothing picked.
    pub fn new(
        key: impl Into<String>,
        repo: Option<String>,
        repos: Vec<Repo>,
        placeholder: impl Into<String>,
    ) -> RepoMenu {
        RepoMenu {
            key: key.into(),
            repo,
            repos,
            placeholder: placeholder.into(),
            any: None,
            heading: "Repository".into(),
            gitlab: false,
        }
    }

    /// A first row that picks none of them, where the list can draw them all.
    pub fn any(mut self, label: impl Into<String>) -> Self {
        self.any = Some(label.into());
        self
    }

    /// The menu's label, for a list of something other than repositories.
    pub fn heading(mut self, heading: impl Into<String>) -> Self {
        self.heading = heading.into();
        self
    }

    /// The pick lives on GitLab, so the trigger wears its mark.
    pub fn gitlab(mut self, gitlab: bool) -> Self {
        self.gitlab = gitlab;
        self
    }

    /// The pill: the repository's name without its owner, which the menu's rows
    /// carry. Nothing where there is nothing to choose between.
    pub fn trigger<S: 'static>(
        &self,
        look: &Look,
        open: bool,
        press: impl Fn(&mut S, &mut Tx) + 'static,
    ) -> Option<El> {
        if self.repos.is_empty() {
            return None;
        }
        let c = &look.c;
        let ink = match self.repo {
            Some(_) => look.var("--sidebar-accent-foreground"),
            None => c.muted_foreground,
        };
        let lit = |e: El| match self.repo {
            Some(_) => e.color(ink),
            None => e
                .color(ink)
                .group_color(c.foreground)
                .group_motion(css_transition(), css_transition()),
        };
        let name = match &self.repo {
            Some(repo) => repo.split_once('/').map_or(repo.as_str(), |(_, name)| name),
            None => &self.placeholder,
        };
        let mark = if self.gitlab { &dray::GIT_LAB } else { &dray::GIT_HUB };
        let e = row()
            .key(self.key.clone())
            .role("button")
            .label(name)
            .focusable(true)
            .expanded(open)
            .hover_group_pointer()
            .items_center()
            .gap(4.0)
            .px(10.0)
            .py(4.0)
            .radius(100.0)
            .child(lit(icon(mark, 14.0)))
            .child(lit(text(name).font(type_::UI).truncate().max_w(160.0)))
            .child(lit(icon(&lucide::CHEVRON_DOWN, 12.0)).opacity(0.6));
        let e = match self.repo {
            Some(_) => e.fill(look.var("--sidebar-accent")),
            None => e,
        };
        Some(menu_trigger(focus_ring(look, e), press))
    }

    /// The menu under the pill: the repositories as `owner/name`, the pick ticked.
    pub fn menu<S: 'static>(
        &self,
        look: &Look,
        layer: &mut Layer,
        on_pick: impl Fn(&mut S, Option<&str>, &mut Tx) + Clone + 'static,
        close: impl Fn(&mut S, &mut Tx) + 'static,
    ) {
        let mut entries = vec![Entry::Label(self.heading.clone())];
        if let Some(any) = &self.any {
            let pick = on_pick.clone();
            entries.push(
                Item::new(any)
                    .checkbox(self.repo.is_none())
                    .on_select(move |s, tx| pick(s, None, tx))
                    .into(),
            );
            entries.push(Entry::Separator);
        }
        entries.extend(self.repos.iter().map(|repo| {
            let (pick, id) = (on_pick.clone(), repo.id.clone());
            Item::new(&repo.name)
                .checkbox(self.repo.as_ref() == Some(&repo.id))
                .on_select(move |s, tx| pick(s, Some(&id), tx))
                .into()
        }));
        Menu::new(
            format!("{}/menu", self.key),
            At::Key(self.key.clone(), Side::Bottom),
            entries,
        )
        .width(256.0)
        .build(look, layer, close);
    }
}

/// A session a bot row's Diff or Files tab can show.
pub struct PickOption {
    pub session: String,
    pub title: String,
    /// Its bot's face or its bubble, 14px.
    pub face: El,
}

/// The first row of such a tab's side column: which session it shows. `current`
/// is the pick as drawn, which may be no option any more: a task settled since
/// keeps its tab.
pub fn pick_target<S: 'static>(
    look: &Look,
    key: &str,
    face: El,
    title: &str,
    open: bool,
    press: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let c = &look.c;
    let trigger = row()
        .key(key)
        .role("button")
        .label(format!("Showing {title}. Pick another"))
        .focusable(true)
        .expanded(open)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .px(8.0)
        .py(4.0)
        .radius(radius::MD)
        .hover_fill(fade(c.foreground, 0.05))
        .hover_motion(css_transition(), css_transition())
        .child(face)
        .child(
            text(title)
                .font(type_::UI)
                .color(c.foreground)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(icon(&lucide::CHEVRON_DOWN, 14.0).color(c.muted_foreground));
    row()
        .h(36.0)
        .w_full()
        .items_center()
        .px(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], c.border)
        .border_layout()
        .child(menu_trigger(focus_ring(look, trigger), press))
}

/// The menu under [`pick_target`]'s trigger, as wide as it and never under 224.
pub fn pick_target_menu<S: 'static>(
    look: &Look,
    layer: &mut Layer,
    key: &str,
    options: Vec<PickOption>,
    value: &str,
    on_pick: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
    close: impl Fn(&mut S, &mut Tx) + 'static,
) {
    let entries = options
        .into_iter()
        .map(|option| {
            let pick = on_pick.clone();
            Item::new(option.title)
                .lead(option.face)
                .truncate()
                .checked(option.session == value)
                .on_select(move |s, tx| pick(s, &option.session, tx))
                .into()
        })
        .collect();
    Menu::new(format!("{key}/menu"), At::Key(key.to_owned(), Side::Bottom), entries)
        .min_width(224.0)
        .ui_text()
        .build(look, layer, close);
}
