use rune::Tx;
use ui_base::{Action, App, Part};

/// Stands for the parts next door: takes what is asked of them, and remembers it.
struct Neighbour;

#[derive(Default)]
pub struct Heard(pub Vec<Action>);

impl Part for Neighbour {
    fn id(&self) -> &'static str {
        "neighbour"
    }

    fn act(&self, action: &Action, app: &mut App, _: &mut Tx) -> bool {
        app.part_mut::<Heard>().0.push(action.clone());
        true
    }
}

/// This part and its neighbours, with nothing answered.
pub fn app() -> App {
    App::with_parts(&[&crate::AttachProject, &Neighbour])
}
