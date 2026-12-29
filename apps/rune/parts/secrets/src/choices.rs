//! `lib/vaultChoices.ts`: which vaults a card's Save to Vault offers.

use ui_base::dray_core::events::SecretTask;

/// Which vault keeps the value: the card's own machine, or for a bot's card
/// the task's machine it relays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VaultPlace {
    #[default]
    Card,
    Task,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultChoice {
    pub place: VaultPlace,
    pub label: String,
}

/// The machines Save to Vault offers on a card, its default first. A bot's
/// card for a task on another machine offers the bot's and the task's and
/// nothing else; a task's server from before keeps nothing, and leaves the
/// bot's alone.
pub fn vault_choices(card: &str, task: Option<&SecretTask>) -> Vec<VaultChoice> {
    let choice = |place, label: &str| VaultChoice {
        place,
        label: label.into(),
    };
    let mut choices = vec![choice(VaultPlace::Card, card)];
    if let Some(task) = task.filter(|t| t.keeps) {
        choices.push(choice(VaultPlace::Task, &task.machine));
    }
    choices
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(keeps: bool) -> SecretTask {
        SecretTask {
            session_id: "t".into(),
            title: "Task".into(),
            machine: "box-2".into(),
            machine_id: "m2".into(),
            request_id: "r".into(),
            keeps,
            saved_there: false,
            no_passphrase: false,
            locked: false,
        }
    }

    fn offered(card: &str, task: Option<&SecretTask>) -> Vec<(VaultPlace, String)> {
        vault_choices(card, task)
            .into_iter()
            .map(|c| (c.place, c.label))
            .collect()
    }

    #[test]
    fn keeps_a_tasks_own_card_on_its_machine() {
        assert_eq!(offered("box-1", None), [(VaultPlace::Card, "box-1".into())]);
    }

    #[test]
    fn offers_a_bots_machine_first_then_its_tasks_and_nothing_more() {
        assert_eq!(
            offered("bot-box", Some(&task(true))),
            [(VaultPlace::Card, "bot-box".into()), (VaultPlace::Task, "box-2".into())]
        );
    }

    #[test]
    fn offers_no_save_on_a_tasks_server_that_cant_keep_one() {
        assert_eq!(
            offered("bot-box", Some(&task(false))),
            [(VaultPlace::Card, "bot-box".into())]
        );
    }
}
