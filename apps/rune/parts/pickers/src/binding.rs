//! Whose pick a picker shows, and what changing it does.

use rune::Tx;
use ui_base::dray_core::harness::Harness;
use ui_base::dray_core::models::{Effort, Model, ModelId, default_model_for};
use ui_base::dray_core::store::SessionStatus;
use ui_base::new_task::models_of;
use ui_base::store::Control;
use ui_base::{Action, App, ModelPick, json, shortlist};

use crate::State;

/// Whose pick it is.
#[derive(Clone, Debug, PartialEq)]
pub enum For {
    /// The open task's, or the new one's.
    Composer,
    /// The new task's too, drawn again in the New bot dialog, with the server
    /// the bot will run on and the agents signed out there.
    Bot(String, Vec<Harness>),
    /// A box that starts tasks on a pick of its own, and the server they run on.
    Start(ModelPick, String),
}

impl For {
    /// Names its trigger and its menu.
    pub fn id(&self) -> &'static str {
        match self {
            For::Composer => "composer/model",
            For::Bot(..) => "bot-form/model",
            For::Start(..) => "start/model",
        }
    }

    /// The server whose agents it offers.
    pub fn agents_server<'a>(&'a self, bound: &'a Binding) -> &'a str {
        match self {
            For::Bot(server, _) => server,
            _ => &bound.server,
        }
    }

    /// Picks another agent.
    pub fn set_harness(&self, app: &mut App, harness: Harness, tx: &mut Tx) {
        let For::Start(pick, _) = self else {
            if app.offer(&Action::PickAgent { harness, step: false }, tx) {
                return;
            }
            app.chats(|store| store.set_harness(harness));
            return app.act(Action::Picked, tx);
        };
        let kept = app.prefs.get("ade.composerPrefs").cloned().unwrap_or_default();
        let model = kept["modelByHarness"][harness.wire_name()].as_str().map(ModelId::new);
        let model = model.or_else(|| default_model_for(harness)).unwrap_or_default();
        let effort = serde_json::from_value(kept["effortByModel"][model.as_str()].clone()).ok();
        let (fast, on) = (pick.fast, harness);
        app.act(
            Action::PickStartModel(ModelPick {
                harness: on,
                model,
                effort,
                fast,
            }),
            tx,
        );
    }

    /// Picks a model. No effort leaves its own alone.
    pub fn set_model(&self, app: &mut App, model: ModelId, effort: Option<Effort>, tx: &mut Tx) {
        let next = match self {
            For::Start(pick, _) => Action::PickStartModel(ModelPick {
                model,
                effort,
                ..pick.clone()
            }),
            _ => {
                let pick = Action::PickModel {
                    model: model.clone(),
                    effort,
                    step: false,
                };
                if app.offer(&pick, tx) {
                    return;
                }
                app.chats(|store| store.set_model(model, effort));
                Action::Picked
            }
        };
        app.act(next, tx);
    }

    pub fn set_fast(&self, app: &mut App, fast: bool, tx: &mut Tx) {
        let next = match self {
            For::Start(pick, _) => Action::PickStartModel(ModelPick { fast, ..pick.clone() }),
            _ => {
                app.chats(|store| store.set_fast(fast));
                Action::Picked
            }
        };
        app.act(next, tx);
    }

    /// Asks the agent for its models again, dropping what the server kept of them.
    pub fn refresh(&self, app: &mut App) {
        match self {
            For::Start(_, server) => {
                let of = self.clone();
                app.part_mut::<State>().start.loading = true;
                app.call_to(Some(server), "refresh_models", json!({}), move |app, _, _| {
                    of.reload(app)
                });
            }
            _ => app.chats(|store| store.refresh_models()),
        }
    }

    /// Reads the models again as the server has them, of the agent the box is on
    /// by then: a slow answer can come after it moved.
    pub fn reload(&self, app: &mut App) {
        match self {
            For::Start(pick, server) => {
                let now = app.part_mut::<State>().start.of.clone();
                let (server, harness) = now.unwrap_or_else(|| (server.clone(), pick.harness));
                read_start(app, &server, harness);
            }
            _ => app.chats(|store| store.load_models()),
        }
    }
}

/// One picker's pick as it stands, and what it may be changed to.
pub struct Binding<'a> {
    /// The server it runs on.
    pub server: String,
    pub harness: Harness,
    pub model: ModelId,
    pub effort: Option<Effort>,
    /// As asked for, whether or not the model has it.
    pub fast: bool,
    /// The agent's own sentence about fast mode on the newest turn.
    pub fast_note: Option<&'a str>,
    pub models: &'a [Model],
    pub loading: bool,
    /// No task holds it yet.
    pub is_new: bool,
    /// Its task's turn is running.
    pub busy: bool,
    store: Option<&'a ui_base::store::Store>,
}

impl<'a> Binding<'a> {
    pub fn of(app: &'a App, of: &For) -> Binding<'a> {
        if let For::Start(pick, server) = of {
            let state = app.part::<State>().map(|s| &s.start);
            let own = state.filter(|s| s.of.as_ref().is_some_and(|(on, h)| on == server && *h == pick.harness));
            return Binding {
                server: server.clone(),
                harness: pick.harness,
                model: pick.model.clone(),
                effort: pick.effort,
                fast: pick.fast,
                fast_note: None,
                models: own.map_or(&[], |s| &s.list),
                // Not asked for yet, it is about to be.
                loading: own.is_none_or(|s| s.loading),
                is_new: true,
                busy: false,
                store: None,
            };
        }
        let (store, controls) = (&app.store, &app.store.controls);
        let session = app.nav.session.as_deref().filter(|_| !app.nav.page.is_new());
        let running = session.is_some_and(|id| store.status_of(id) == SessionStatus::InProgress);
        Binding {
            server: store.active_server(),
            harness: controls.harness,
            model: controls.model.clone(),
            effort: store.effort(),
            fast: store.fast_picked(),
            fast_note: session.and_then(|id| store.chats.get(id)?.fast_note()),
            models: store.models(),
            loading: store.loading_models(),
            is_new: session.is_none(),
            busy: running,
            store: Some(store),
        }
    }

    /// The picked model's own row.
    pub fn picked(&self) -> Option<&'a Model> {
        self.models.iter().find(|m| m.id == self.model)
    }

    /// This Mac's name for the model, for while its own server has listed none.
    pub fn local_name(&self) -> Option<&'a str> {
        self.store?.local_model_name()
    }

    /// Whether a control waits for the turn to end.
    pub fn locked(&self, control: Control) -> bool {
        self.store.is_some_and(|s| s.locked(control))
    }

    /// What `model` would run at if picked now, so the menu never offers an
    /// effort the send would not use.
    pub fn row_effort(&self, model: &Model) -> Option<Effort> {
        match model.id == self.model {
            true => self.effort,
            false => model.default_effort,
        }
    }
}

/// The models of the agent a [`For::Start`] is on, which no composer asked for.
#[derive(Default)]
pub struct StartList {
    /// The server and the agent the list is of.
    of: Option<(String, Harness)>,
    list: Vec<Model>,
    loading: bool,
    reads: u64,
}

/// Reads what `harness` can run on `server`. Another's list says nothing of it.
pub fn read_start(app: &mut App, server: &str, harness: Harness) {
    let start = &mut app.part_mut::<State>().start;
    let of = Some((server.to_string(), harness));
    if start.of != of {
        start.of = of;
        start.list.clear();
    }
    start.loading = true;
    start.reads += 1;
    let read = start.reads;
    app.call_to(
        Some(server),
        "list_models",
        json!({ "harness": harness }),
        move |app, reply, _| {
            let start = &mut app.part_mut::<State>().start;
            if start.reads != read {
                return;
            }
            start.loading = false;
            let Ok(list) = reply else { return };
            let list = models_of(Some(list));
            start.list.clone_from(&list);
            shortlist::seed_stars(app, harness, &list);
        },
    );
}
